use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemType {
    Note,
    Host,
    Url,
}

impl Default for ItemType {
    fn default() -> Self {
        Self::Note
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub initialized: bool,
    pub unlocked: bool,
    pub vault_id: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub epoch: u64,
    pub item_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    pub id: String,
    pub label: String,
    pub value: Option<String>,
    pub secret: bool,
    pub has_value: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemSummary {
    pub id: String,
    pub item_type: ItemType,
    pub title: String,
    pub preview: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub conflict_count: usize,
    pub secret_count: usize,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDetail {
    pub id: String,
    pub item_type: ItemType,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub fields: Vec<FieldView>,
    pub conflict_count: usize,
    pub version: u64,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldInput {
    #[serde(default)]
    pub id: Option<String>,
    pub label: String,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemInput {
    #[serde(default)]
    pub item_type: ItemType,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub fields: Vec<FieldInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub item: ItemSummary,
    pub score: f64,
    pub matched_fields: Vec<String>,
    pub secret_matched: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictValue {
    pub value: String,
    pub device_id: String,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictInfo {
    pub item_id: String,
    pub field_id: String,
    pub field_label: String,
    pub secret: bool,
    pub values: Vec<ConflictValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StoredField {
    pub id: String,
    pub label: String,
    pub value: String,
    pub secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StoredItem {
    pub id: String,
    pub item_type: ItemType,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub fields: Vec<StoredField>,
    pub version: u64,
    pub created_at: u64,
    pub updated_at: u64,
    pub updated_by: String,
    #[serde(default)]
    pub deleted: bool,
}

impl StoredItem {
    pub(crate) fn field_view(&self, field: &StoredField) -> FieldView {
        FieldView {
            id: field.id.clone(),
            label: field.label.clone(),
            value: if field.secret {
                None
            } else {
                Some(field.value.clone())
            },
            secret: field.secret,
            has_value: !field.value.is_empty(),
        }
    }

    pub(crate) fn to_detail(&self, conflict_count: usize) -> ItemDetail {
        ItemDetail {
            id: self.id.clone(),
            item_type: self.item_type,
            title: self.title.clone(),
            body: self.body.clone(),
            tags: self.tags.clone(),
            pinned: self.pinned,
            fields: self.fields.iter().map(|f| self.field_view(f)).collect(),
            conflict_count,
            version: self.version,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    pub(crate) fn to_summary(&self, conflict_count: usize) -> ItemSummary {
        ItemSummary {
            id: self.id.clone(),
            item_type: self.item_type,
            title: self.title.clone(),
            preview: make_preview(self),
            tags: self.tags.clone(),
            pinned: self.pinned,
            conflict_count,
            secret_count: self.fields.iter().filter(|f| f.secret).count(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

pub(crate) fn make_preview(item: &StoredItem) -> String {
    let raw = if !item.body.trim().is_empty() {
        item.body
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
    } else {
        item.fields
            .iter()
            .find(|field| !field.secret && !field.value.trim().is_empty())
            .map(|field| field.value.as_str())
            .unwrap_or("")
    };
    let compact = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = compact.chars();
    let preview: String = chars.by_ref().take(110).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}
