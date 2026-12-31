#[macro_export]
macro_rules! string_enum {
    ($(#[$meta:meta])* pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $($(#[$vmeta])* #[serde(rename = $text)] $variant),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            pub fn parse(value: &str) -> Option<Self> {
                match value {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

macro_rules! op_table {
    ($($ty:ident = $name:literal: $params:ty => $output:ty $(, $validate:ident)?;)+) => {
        $(
            pub enum $ty {}

            impl Op for $ty {
                const NAME: &'static str = $name;
                type Params = $params;
                type Output = $output;
                $(const VALIDATOR: Option<$crate::conditional::Validator<Self::Output>> =
                    Some($crate::conditional::$validate);)?
            }
        )+

        pub const NAMES: &[&str] = &[$($name),+];
    };
}

pub(crate) use op_table;
