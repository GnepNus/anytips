use std::{
    fmt,
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    time::Duration,
};

use snow::{Builder, HandshakeState, TransportState, params::NoiseParams};
use subtle::ConstantTimeEq;

use crate::{
    error::{Result, SyncError},
    identity::DeviceIdentity,
    pairing::PairingCode,
};

pub const DEFAULT_MAX_FRAME_SIZE: usize = 16 * 1024 * 1024;
pub const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEFAULT_IO_TIMEOUT: Duration = Duration::from_secs(60);

const NOISE_PAIRING: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
const NOISE_TRUSTED: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const MAX_NOISE_MESSAGE: usize = 65_535;
const MAX_PLAINTEXT_CHUNK: usize = 60_000;
const FINAL_CHUNK: u8 = 0x01;
const HANDSHAKE_CONFIRM: &[u8] = b"AnyTips secure channel v1";

#[derive(Debug, Clone)]
pub struct ChannelConfig {
    pub handshake_timeout: Duration,
    pub io_timeout: Duration,
    pub max_frame_size: usize,
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            handshake_timeout: DEFAULT_HANDSHAKE_TIMEOUT,
            io_timeout: DEFAULT_IO_TIMEOUT,
            max_frame_size: DEFAULT_MAX_FRAME_SIZE,
        }
    }
}

/// Authenticated, encrypted TCP channel using Noise transport mode.
///
/// `Noise_XX` authenticates both static X25519 keys. Pairing additionally mixes
/// a one-time high-entropy PSK in handshake message 3. A post-handshake
/// confirmation avoids returning success before the responder has validated the
/// initiator's final handshake message.
pub struct SecureChannel {
    stream: TcpStream,
    transport: TransportState,
    peer_static_key: [u8; 32],
    config: ChannelConfig,
}

impl fmt::Debug for SecureChannel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SecureChannel")
            .field("peer_static_key", &crate::to_base64(&self.peer_static_key))
            .field("max_frame_size", &self.config.max_frame_size)
            .finish_non_exhaustive()
    }
}

impl SecureChannel {
    pub fn connect_pairing(
        stream: TcpStream,
        identity: &DeviceIdentity,
        code: &PairingCode,
    ) -> Result<Self> {
        Self::connect_pairing_with_config(stream, identity, code, ChannelConfig::default())
    }

    pub fn connect_pairing_with_config(
        stream: TcpStream,
        identity: &DeviceIdentity,
        code: &PairingCode,
        config: ChannelConfig,
    ) -> Result<Self> {
        validate_config(&config)?;
        let psk = code.derive_psk()?;
        let mut stream = prepare_stream(stream, &config)?;
        let params = parse_params(NOISE_PAIRING)?;
        let mut handshake = Builder::new(params)
            .local_private_key(identity.private_key())?
            .psk(3, &psk)?
            .build_initiator()?;

        initiate_handshake(&mut stream, &mut handshake)?;
        let transport = handshake.into_transport_mode()?;
        let peer_static_key = extract_peer_key(&transport)?;
        Self::finish_channel(stream, transport, peer_static_key, config)
    }

    pub fn accept_pairing(
        stream: TcpStream,
        identity: &DeviceIdentity,
        code: &PairingCode,
    ) -> Result<Self> {
        Self::accept_pairing_with_config(stream, identity, code, ChannelConfig::default())
    }

    pub fn accept_pairing_with_config(
        stream: TcpStream,
        identity: &DeviceIdentity,
        code: &PairingCode,
        config: ChannelConfig,
    ) -> Result<Self> {
        validate_config(&config)?;
        let psk = code.derive_psk()?;
        let mut stream = prepare_stream(stream, &config)?;
        let params = parse_params(NOISE_PAIRING)?;
        let mut handshake = Builder::new(params)
            .local_private_key(identity.private_key())?
            .psk(3, &psk)?
            .build_responder()?;

        respond_handshake(&mut stream, &mut handshake)?;
        let transport = handshake.into_transport_mode()?;
        let peer_static_key = extract_peer_key(&transport)?;
        Self::finish_channel(stream, transport, peer_static_key, config)
    }

    pub fn connect_trusted(
        stream: TcpStream,
        identity: &DeviceIdentity,
        expected_peer_key: [u8; 32],
    ) -> Result<Self> {
        Self::connect_trusted_with_config(
            stream,
            identity,
            expected_peer_key,
            ChannelConfig::default(),
        )
    }

    pub fn connect_trusted_with_config(
        stream: TcpStream,
        identity: &DeviceIdentity,
        expected_peer_key: [u8; 32],
        config: ChannelConfig,
    ) -> Result<Self> {
        validate_config(&config)?;
        let mut stream = prepare_stream(stream, &config)?;
        let params = parse_params(NOISE_TRUSTED)?;
        let mut handshake = Builder::new(params)
            .local_private_key(identity.private_key())?
            .build_initiator()?;

        initiate_handshake(&mut stream, &mut handshake)?;
        let transport = handshake.into_transport_mode()?;
        let peer_static_key = extract_peer_key(&transport)?;
        verify_peer_key(&peer_static_key, expected_peer_key)?;
        Self::finish_channel(stream, transport, peer_static_key, config)
    }

    pub fn accept_trusted(
        stream: TcpStream,
        identity: &DeviceIdentity,
        expected_peer_key: [u8; 32],
    ) -> Result<Self> {
        Self::accept_trusted_with_config(
            stream,
            identity,
            expected_peer_key,
            ChannelConfig::default(),
        )
    }

    /// Accepts a trusted-protocol connection when the caller cannot know the
    /// peer from its source address.
    ///
    /// The channel performs `Noise_XX` and the encrypted confirmation exchange,
    /// then exposes the authenticated static key via
    /// [`peer_static_key`](Self::peer_static_key). **The caller must immediately
    /// compare that key with `PeerRegistry` and close/reject unknown or revoked
    /// peers before interpreting any application frame.**
    pub fn accept_authenticated(stream: TcpStream, identity: &DeviceIdentity) -> Result<Self> {
        Self::accept_authenticated_with_config(stream, identity, ChannelConfig::default())
    }

    /// Configurable variant of [`accept_authenticated`](Self::accept_authenticated).
    pub fn accept_authenticated_with_config(
        stream: TcpStream,
        identity: &DeviceIdentity,
        config: ChannelConfig,
    ) -> Result<Self> {
        validate_config(&config)?;
        let mut stream = prepare_stream(stream, &config)?;
        let params = parse_params(NOISE_TRUSTED)?;
        let mut handshake = Builder::new(params)
            .local_private_key(identity.private_key())?
            .build_responder()?;

        respond_handshake(&mut stream, &mut handshake)?;
        let transport = handshake.into_transport_mode()?;
        let peer_static_key = extract_peer_key(&transport)?;
        Self::finish_channel(stream, transport, peer_static_key, config)
    }

    pub fn accept_trusted_with_config(
        stream: TcpStream,
        identity: &DeviceIdentity,
        expected_peer_key: [u8; 32],
        config: ChannelConfig,
    ) -> Result<Self> {
        validate_config(&config)?;
        let mut stream = prepare_stream(stream, &config)?;
        let params = parse_params(NOISE_TRUSTED)?;
        let mut handshake = Builder::new(params)
            .local_private_key(identity.private_key())?
            .build_responder()?;

        respond_handshake(&mut stream, &mut handshake)?;
        let transport = handshake.into_transport_mode()?;
        let peer_static_key = extract_peer_key(&transport)?;
        verify_peer_key(&peer_static_key, expected_peer_key)?;
        Self::finish_channel(stream, transport, peer_static_key, config)
    }

    fn finish_channel(
        stream: TcpStream,
        transport: TransportState,
        peer_static_key: [u8; 32],
        config: ChannelConfig,
    ) -> Result<Self> {
        stream.set_read_timeout(Some(config.io_timeout))?;
        stream.set_write_timeout(Some(config.io_timeout))?;
        let mut channel = Self {
            stream,
            transport,
            peer_static_key,
            config,
        };
        let confirmation = match channel
            .send_frame(HANDSHAKE_CONFIRM)
            .and_then(|_| channel.recv_frame())
        {
            Ok(confirmation) => confirmation,
            Err(_) => {
                let _ = channel.stream.shutdown(Shutdown::Both);
                return Err(SyncError::AuthenticationFailed);
            }
        };
        let valid = confirmation.len() == HANDSHAKE_CONFIRM.len()
            && bool::from(confirmation.as_slice().ct_eq(HANDSHAKE_CONFIRM));
        if !valid {
            let _ = channel.stream.shutdown(Shutdown::Both);
            return Err(SyncError::AuthenticationFailed);
        }
        Ok(channel)
    }

    pub fn peer_static_key(&self) -> [u8; 32] {
        self.peer_static_key
    }

    pub fn send_frame(&mut self, payload: &[u8]) -> Result<()> {
        if payload.is_empty() {
            return Err(SyncError::EmptyFrame);
        }
        if payload.len() > self.config.max_frame_size {
            return Err(SyncError::FrameTooLarge {
                limit: self.config.max_frame_size,
            });
        }

        let chunks = payload.chunks(MAX_PLAINTEXT_CHUNK);
        let chunk_count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            let is_final = index + 1 == chunk_count;
            let mut plaintext = Vec::with_capacity(chunk.len() + 1);
            plaintext.push(if is_final { FINAL_CHUNK } else { 0 });
            plaintext.extend_from_slice(chunk);

            let mut ciphertext = vec![0_u8; plaintext.len() + 16];
            let encrypted_len = self.transport.write_message(&plaintext, &mut ciphertext)?;
            ciphertext.truncate(encrypted_len);
            write_wire_message(&mut self.stream, &ciphertext)?;
        }
        Ok(())
    }

    pub fn recv_frame(&mut self) -> Result<Vec<u8>> {
        let mut frame = Vec::new();
        loop {
            let ciphertext = read_wire_message(&mut self.stream, MAX_NOISE_MESSAGE)?;
            let mut plaintext = vec![0_u8; ciphertext.len()];
            let decrypted_len = self.transport.read_message(&ciphertext, &mut plaintext)?;
            if decrypted_len < 2 {
                return Err(SyncError::Protocol);
            }
            let flags = plaintext[0];
            if flags & !FINAL_CHUNK != 0 {
                return Err(SyncError::Protocol);
            }
            let data = &plaintext[1..decrypted_len];
            let new_len = frame
                .len()
                .checked_add(data.len())
                .ok_or(SyncError::FrameTooLarge {
                    limit: self.config.max_frame_size,
                })?;
            if new_len > self.config.max_frame_size {
                return Err(SyncError::FrameTooLarge {
                    limit: self.config.max_frame_size,
                });
            }
            frame.extend_from_slice(data);
            if flags & FINAL_CHUNK != 0 {
                return Ok(frame);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn test_stream_mut(&mut self) -> &mut TcpStream {
        &mut self.stream
    }
}

fn validate_config(config: &ChannelConfig) -> Result<()> {
    if config.max_frame_size == 0 || config.max_frame_size > DEFAULT_MAX_FRAME_SIZE {
        return Err(SyncError::InvalidInput(format!(
            "max_frame_size must be between 1 and {DEFAULT_MAX_FRAME_SIZE}"
        )));
    }
    if config.handshake_timeout.is_zero() || config.io_timeout.is_zero() {
        return Err(SyncError::InvalidInput(
            "channel timeouts must be greater than zero".to_owned(),
        ));
    }
    Ok(())
}

fn prepare_stream(stream: TcpStream, config: &ChannelConfig) -> Result<TcpStream> {
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(config.handshake_timeout))?;
    stream.set_write_timeout(Some(config.handshake_timeout))?;
    Ok(stream)
}

fn parse_params(protocol: &str) -> Result<NoiseParams> {
    protocol
        .parse()
        .map_err(|_| SyncError::InvalidInput("invalid Noise protocol name".to_owned()))
}

fn initiate_handshake(stream: &mut TcpStream, noise: &mut HandshakeState) -> Result<()> {
    let mut message = vec![0_u8; MAX_NOISE_MESSAGE];
    let first_len = noise.write_message(&[], &mut message)?;
    write_wire_message(stream, &message[..first_len])?;

    let reply = read_wire_message(stream, MAX_NOISE_MESSAGE)?;
    let mut scratch = vec![0_u8; MAX_NOISE_MESSAGE];
    noise.read_message(&reply, &mut scratch)?;

    let final_len = noise.write_message(&[], &mut message)?;
    write_wire_message(stream, &message[..final_len])
}

fn respond_handshake(stream: &mut TcpStream, noise: &mut HandshakeState) -> Result<()> {
    let first = read_wire_message(stream, MAX_NOISE_MESSAGE)?;
    let mut message = vec![0_u8; MAX_NOISE_MESSAGE];
    noise.read_message(&first, &mut message)?;

    let second_len = noise.write_message(&[], &mut message)?;
    write_wire_message(stream, &message[..second_len])?;

    let third = read_wire_message(stream, MAX_NOISE_MESSAGE)?;
    noise.read_message(&third, &mut message)?;
    Ok(())
}

fn extract_peer_key(transport: &TransportState) -> Result<[u8; 32]> {
    let key = transport
        .get_remote_static()
        .ok_or(SyncError::AuthenticationFailed)?;
    if key.len() != 32 {
        return Err(SyncError::AuthenticationFailed);
    }
    let mut output = [0_u8; 32];
    output.copy_from_slice(key);
    Ok(output)
}

fn verify_peer_key(actual: &[u8; 32], expected: [u8; 32]) -> Result<()> {
    if bool::from(actual.as_slice().ct_eq(expected.as_slice())) {
        Ok(())
    } else {
        Err(SyncError::UntrustedPeer)
    }
}

fn write_wire_message(stream: &mut TcpStream, ciphertext: &[u8]) -> Result<()> {
    let len = u32::try_from(ciphertext.len()).map_err(|_| SyncError::Protocol)?;
    if ciphertext.is_empty() || ciphertext.len() > MAX_NOISE_MESSAGE {
        return Err(SyncError::Protocol);
    }
    stream.write_all(&len.to_be_bytes())?;
    stream.write_all(ciphertext)?;
    stream.flush()?;
    Ok(())
}

fn read_wire_message(stream: &mut TcpStream, maximum: usize) -> Result<Vec<u8>> {
    let mut length_bytes = [0_u8; 4];
    stream.read_exact(&mut length_bytes)?;
    let length = u32::from_be_bytes(length_bytes) as usize;
    if length == 0 || length > maximum || length > MAX_NOISE_MESSAGE {
        return Err(SyncError::FrameTooLarge { limit: maximum });
    }
    let mut ciphertext = vec![0_u8; length];
    stream.read_exact(&mut ciphertext)?;
    Ok(ciphertext)
}

#[cfg(test)]
mod tests {
    use std::{
        net::{Ipv4Addr, SocketAddrV4, TcpListener},
        thread,
    };

    use super::*;
    use crate::pairing::DEFAULT_PAIRING_TTL;

    fn identity(id: &str, byte: u8) -> DeviceIdentity {
        DeviceIdentity::from_secret_bytes(id, id, [byte; 32]).unwrap()
    }

    fn short_config() -> ChannelConfig {
        ChannelConfig {
            handshake_timeout: Duration::from_secs(3),
            io_timeout: Duration::from_secs(3),
            max_frame_size: DEFAULT_MAX_FRAME_SIZE,
        }
    }

    fn loopback_listener() -> (TcpListener, String) {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap().to_string();
        (listener, address)
    }

    #[test]
    fn pairing_channel_round_trips_large_frames_in_both_directions() {
        let (listener, address) = loopback_listener();
        let code = PairingCode::generate(DEFAULT_PAIRING_TTL);
        let server_code = PairingCode::from_manual(code.value(), DEFAULT_PAIRING_TTL).unwrap();
        let client_identity = identity("device-a", 1);
        let server_identity = identity("device-b", 2);
        let expected_client_key = client_identity.public_key();
        let expected_server_key = server_identity.public_key();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut channel = SecureChannel::accept_pairing_with_config(
                stream,
                &server_identity,
                &server_code,
                short_config(),
            )
            .unwrap();
            assert_eq!(channel.peer_static_key(), expected_client_key);
            let first = channel.recv_frame().unwrap();
            assert_eq!(first, vec![0x5A; 130_000]);
            channel.send_frame(&vec![0xA5; 90_001]).unwrap();
            channel
        });

        let stream = TcpStream::connect(&address).unwrap();
        let mut client = SecureChannel::connect_pairing_with_config(
            stream,
            &client_identity,
            &code,
            short_config(),
        )
        .unwrap();
        assert_eq!(client.peer_static_key(), expected_server_key);
        client.send_frame(&vec![0x5A; 130_000]).unwrap();
        assert_eq!(client.recv_frame().unwrap(), vec![0xA5; 90_001]);
        server.join().unwrap();
    }

    #[test]
    fn wrong_pairing_code_fails_authentication() {
        let (listener, address) = loopback_listener();
        let server_code = PairingCode::from_manual("ABCDEFGH", DEFAULT_PAIRING_TTL).unwrap();
        let client_code = PairingCode::from_manual("ABCDEFGJ", DEFAULT_PAIRING_TTL).unwrap();
        let server_identity = identity("device-b", 2);
        let client_identity = identity("device-a", 1);

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            SecureChannel::accept_pairing_with_config(
                stream,
                &server_identity,
                &server_code,
                short_config(),
            )
            .unwrap_err()
        });

        let stream = TcpStream::connect(&address).unwrap();
        let client_error = match SecureChannel::connect_pairing_with_config(
            stream,
            &client_identity,
            &client_code,
            short_config(),
        ) {
            Ok(_) => panic!("mismatched codes must not establish a channel"),
            Err(error) => error,
        };
        let server_error = server.join().unwrap();
        assert!(matches!(client_error, SyncError::AuthenticationFailed));
        assert!(matches!(server_error, SyncError::AuthenticationFailed));
    }

    #[test]
    fn trusted_channel_requires_the_expected_public_key() {
        let (listener, address) = loopback_listener();
        let server_identity = identity("device-b", 2);
        let client_identity = identity("device-a", 1);
        let expected_client_key = client_identity.public_key();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            SecureChannel::accept_trusted_with_config(
                stream,
                &server_identity,
                expected_client_key,
                short_config(),
            )
        });

        let stream = TcpStream::connect(&address).unwrap();
        let error = match SecureChannel::connect_trusted_with_config(
            stream,
            &client_identity,
            [99_u8; 32],
            short_config(),
        ) {
            Ok(_) => panic!("an unexpected peer public key must be rejected"),
            Err(error) => error,
        };
        assert!(matches!(error, SyncError::UntrustedPeer));
        assert!(matches!(
            server.join().unwrap().unwrap_err(),
            SyncError::AuthenticationFailed
        ));
    }

    #[test]
    fn oversized_frame_is_rejected_before_network_write() {
        let (listener, address) = loopback_listener();
        let code = PairingCode::generate(DEFAULT_PAIRING_TTL);
        let server_code = PairingCode::from_manual(code.value(), DEFAULT_PAIRING_TTL).unwrap();
        let server_identity = identity("device-b", 2);
        let client_identity = identity("device-a", 1);
        let mut config = short_config();
        config.max_frame_size = 1024;
        let server_config = config.clone();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut channel = SecureChannel::accept_pairing_with_config(
                stream,
                &server_identity,
                &server_code,
                server_config,
            )
            .unwrap();
            channel.recv_frame()
        });

        let stream = TcpStream::connect(&address).unwrap();
        let mut client =
            SecureChannel::connect_pairing_with_config(stream, &client_identity, &code, config)
                .unwrap();
        let error = client.send_frame(&vec![1_u8; 1025]).unwrap_err();
        assert!(matches!(error, SyncError::FrameTooLarge { .. }));
        drop(client);
        assert!(server.join().unwrap().is_err());
    }

    #[test]
    fn forged_transport_frame_fails_authentication() {
        let (listener, address) = loopback_listener();
        let code = PairingCode::generate(DEFAULT_PAIRING_TTL);
        let server_code = PairingCode::from_manual(code.value(), DEFAULT_PAIRING_TTL).unwrap();
        let server_identity = identity("device-b", 2);
        let client_identity = identity("device-a", 1);

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut channel = SecureChannel::accept_pairing_with_config(
                stream,
                &server_identity,
                &server_code,
                short_config(),
            )
            .unwrap();
            channel.recv_frame().unwrap_err()
        });

        let stream = TcpStream::connect(&address).unwrap();
        let mut client = SecureChannel::connect_pairing_with_config(
            stream,
            &client_identity,
            &code,
            short_config(),
        )
        .unwrap();
        write_wire_message(client.test_stream_mut(), &[7_u8; 32]).unwrap();
        let error = server.join().unwrap();
        assert!(matches!(error, SyncError::AuthenticationFailed));
    }

    #[test]
    fn authenticated_accept_exposes_peer_key_for_registry_check() {
        let (listener, address) = loopback_listener();
        let server_identity = identity("device-b", 2);
        let client_identity = identity("device-a", 1);
        let client_public = client_identity.public_key();
        let server_public = server_identity.public_key();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut channel = SecureChannel::accept_authenticated_with_config(
                stream,
                &server_identity,
                short_config(),
            )
            .unwrap();
            assert_eq!(channel.peer_static_key(), client_public);
            let request = channel.recv_frame().unwrap();
            channel.send_frame(&request).unwrap();
        });

        let stream = TcpStream::connect(&address).unwrap();
        let mut client = SecureChannel::connect_trusted_with_config(
            stream,
            &client_identity,
            server_public,
            short_config(),
        )
        .unwrap();
        client.send_frame(b"registry-check").unwrap();
        assert_eq!(client.recv_frame().unwrap(), b"registry-check");
        server.join().unwrap();
    }

    #[test]
    fn zero_length_frame_is_rejected() {
        let (listener, address) = loopback_listener();
        let code = PairingCode::generate(DEFAULT_PAIRING_TTL);
        let server_code = PairingCode::from_manual(code.value(), DEFAULT_PAIRING_TTL).unwrap();
        let server_identity = identity("device-b", 2);
        let client_identity = identity("device-a", 1);

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut channel = SecureChannel::accept_pairing_with_config(
                stream,
                &server_identity,
                &server_code,
                short_config(),
            )
            .unwrap();
            channel.recv_frame().unwrap_err()
        });

        let stream = TcpStream::connect(&address).unwrap();
        let mut client = SecureChannel::connect_pairing_with_config(
            stream,
            &client_identity,
            &code,
            short_config(),
        )
        .unwrap();
        client
            .test_stream_mut()
            .write_all(&0_u32.to_be_bytes())
            .unwrap();
        client.test_stream_mut().flush().unwrap();
        assert!(matches!(
            server.join().unwrap(),
            SyncError::FrameTooLarge { .. }
        ));
    }
}
