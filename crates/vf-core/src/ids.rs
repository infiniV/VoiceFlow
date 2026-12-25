use serde::{Deserialize, Serialize};

macro_rules! id {
    ($name:ident, $inner:ty) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
        #[serde(transparent)]
        pub struct $name(pub $inner);
    };
}

id!(SessionId, u64);
id!(DictationId, i64);
id!(RecordingId, i64);
id!(EntryId, i64);
id!(ModelId, String);
id!(ProviderId, String);
id!(AppId, String);
id!(DeviceKey, String);

impl Copy for SessionId {}
impl Copy for DictationId {}
impl Copy for RecordingId {}
impl Copy for EntryId {}

impl SessionId {
    pub fn next(self) -> SessionId {
        SessionId(self.0 + 1)
    }
}

impl std::fmt::Display for ModelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
