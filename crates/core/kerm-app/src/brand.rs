//! Pure 7×7 dot-matrix brand icon pixel data shared across all `kerm` frontends.

/// Canonical 7×7 dot-matrix glyphs for the `kerm` suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrandIcon {
    /// Suite master `K` mark (`KRM-00`).
    Kerm,
    /// `kerm-chat` speech bubble with typing dots (`KRM-01`).
    Chat,
    /// `kerm-meet` three-bar voice waves (`KRM-02`).
    Meet,
    /// `kerm-mail` envelope (`KRM-03`).
    Mail,
    /// `kerm-drive` cloud folder (`KRM-04`).
    Drive,
    /// `kerm-cal` calendar grid (`KRM-05`).
    Cal,
    /// `kerm-contacts` directory silhouette (`KRM-06`).
    Contacts,
    /// `kerm-paste` encrypted snippet clipboard (`KRM-07`).
    Paste,
    /// `kerm-transfer` file transfer arrow (`KRM-08`).
    Transfer,
    /// `kerm-euria` AI sparkle (`KRM-09`).
    Euria,
}

const MATRIX_KERM: [[u8; 7]; 7] = [
    [0, 1, 0, 0, 0, 2, 0],
    [0, 1, 0, 0, 2, 0, 0],
    [0, 1, 0, 2, 0, 0, 0],
    [0, 1, 1, 0, 0, 0, 0],
    [0, 1, 0, 1, 0, 0, 0],
    [0, 1, 0, 0, 1, 0, 0],
    [0, 1, 0, 0, 0, 1, 0],
];

const MATRIX_CHAT: [[u8; 7]; 7] = [
    [0, 1, 1, 1, 1, 1, 0],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 2, 0, 2, 0, 2, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [0, 1, 1, 1, 1, 1, 0],
    [0, 0, 1, 0, 0, 0, 0],
    [0, 1, 0, 0, 0, 0, 0],
];

const MATRIX_MEET: [[u8; 7]; 7] = [
    [0, 0, 0, 2, 0, 0, 0],
    [0, 0, 0, 2, 0, 0, 0],
    [0, 1, 0, 2, 0, 1, 0],
    [0, 1, 0, 2, 0, 1, 0],
    [0, 1, 0, 2, 0, 1, 0],
    [0, 0, 0, 2, 0, 0, 0],
    [0, 0, 0, 2, 0, 0, 0],
];

const MATRIX_MAIL: [[u8; 7]; 7] = [
    [0, 0, 0, 0, 0, 0, 0],
    [1, 1, 1, 1, 1, 1, 1],
    [1, 2, 0, 0, 0, 2, 1],
    [1, 0, 2, 0, 2, 0, 1],
    [1, 0, 0, 2, 0, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_DRIVE: [[u8; 7]; 7] = [
    [0, 0, 0, 0, 0, 0, 0],
    [0, 2, 2, 0, 0, 0, 0],
    [1, 1, 1, 1, 1, 1, 0],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 2, 2, 2, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_CAL: [[u8; 7]; 7] = [
    [0, 2, 0, 0, 0, 2, 0],
    [1, 1, 1, 1, 1, 1, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 1, 0, 1, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 1, 0, 2, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_CONTACTS: [[u8; 7]; 7] = [
    [0, 0, 2, 2, 2, 0, 0],
    [0, 0, 2, 0, 2, 0, 0],
    [0, 0, 2, 2, 2, 0, 0],
    [0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 1, 1, 0],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_PASTE: [[u8; 7]; 7] = [
    [0, 0, 2, 2, 2, 0, 0],
    [0, 1, 0, 0, 0, 1, 0],
    [0, 1, 0, 0, 0, 1, 0],
    [0, 1, 0, 2, 2, 1, 0],
    [0, 1, 0, 2, 0, 1, 0],
    [0, 1, 0, 0, 0, 1, 0],
    [0, 1, 1, 1, 1, 1, 0],
];

const MATRIX_TRANSFER: [[u8; 7]; 7] = [
    [0, 0, 2, 2, 2, 2, 0],
    [0, 0, 0, 0, 2, 2, 0],
    [0, 0, 0, 2, 0, 2, 0],
    [0, 0, 2, 0, 0, 2, 0],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_EURIA: [[u8; 7]; 7] = [
    [0, 0, 0, 2, 0, 0, 0],
    [0, 1, 0, 2, 0, 0, 0],
    [0, 0, 2, 2, 2, 0, 0],
    [2, 2, 2, 1, 2, 2, 2],
    [0, 0, 2, 2, 2, 0, 0],
    [0, 0, 0, 2, 0, 1, 0],
    [0, 0, 0, 2, 0, 0, 0],
];

impl BrandIcon {
    /// Returns the hardware-style module serial code (`KRM-00` .. `KRM-09`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Kerm => "KRM-00",
            Self::Chat => "KRM-01",
            Self::Meet => "KRM-02",
            Self::Mail => "KRM-03",
            Self::Drive => "KRM-04",
            Self::Cal => "KRM-05",
            Self::Contacts => "KRM-06",
            Self::Paste => "KRM-07",
            Self::Transfer => "KRM-08",
            Self::Euria => "KRM-09",
        }
    }

    /// Returns the 7×7 dot matrix where `0` = subtle grid dot, `1` = foreground dot, `2` = accent dot.
    #[must_use]
    pub const fn matrix(self) -> [[u8; 7]; 7] {
        match self {
            Self::Kerm => MATRIX_KERM,
            Self::Chat => MATRIX_CHAT,
            Self::Meet => MATRIX_MEET,
            Self::Mail => MATRIX_MAIL,
            Self::Drive => MATRIX_DRIVE,
            Self::Cal => MATRIX_CAL,
            Self::Contacts => MATRIX_CONTACTS,
            Self::Paste => MATRIX_PASTE,
            Self::Transfer => MATRIX_TRANSFER,
            Self::Euria => MATRIX_EURIA,
        }
    }
}
