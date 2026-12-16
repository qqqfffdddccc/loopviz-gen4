//! Встроенные модули: моды v2, собранные bun из `apps/native/builtin-src` в `apps/native/builtin`.
//! Код вшит в бинарник, поэтому приложение не зависит от файлов рядом с собой.

pub struct Builtin {
    pub id: &'static str,
    pub manifest: &'static str,
    pub source: &'static str,
}

macro_rules! builtins {
    ($($id:literal),* $(,)?) => {
        pub const BUILTINS: &[Builtin] = &[$(Builtin {
            id: $id,
            manifest: include_str!(concat!("../../../builtin/", $id, "/manifest.json")),
            source: include_str!(concat!("../../../builtin/", $id, "/index.js")),
        }),*];
    };
}

include!("builtin_list.rs");
