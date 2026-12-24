//! Code made from the two protocol files in `protocols/`. Hyprland offers `vicinae_hotkey_v1` since 0.56 and
//! `xx_hotkey_v1` since 0.57.
#![allow(
    dead_code,
    missing_docs,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unused_imports,
    unused_unsafe,
    unused_variables,
    clippy::all,
    reason = "generated code"
)]

macro_rules! client {
    ($name:ident, $path:literal) => {
        pub mod $name {
            use wayland_client;
            use wayland_client::protocol::*;

            pub mod __interfaces {
                use wayland_client::protocol::__interfaces::*;
                wayland_scanner::generate_interfaces!($path);
            }
            use self::__interfaces::*;

            wayland_scanner::generate_client_code!($path);
        }
    };
}

client!(vicinae, "protocols/vicinae-hotkey-v1.xml");
client!(xx, "protocols/xx-hotkey-v1.xml");

#[cfg(test)]
macro_rules! server {
    ($name:ident, $path:literal) => {
        pub mod $name {
            use wayland_server;
            use wayland_server::protocol::*;

            pub mod __interfaces {
                use wayland_server::protocol::__interfaces::*;
                wayland_scanner::generate_interfaces!($path);
            }
            use self::__interfaces::*;

            wayland_scanner::generate_server_code!($path);
        }
    };
}

#[cfg(test)]
server!(vicinae_server, "tests/protocols/vicinae-hotkey-newer.xml");
#[cfg(test)]
server!(xx_server, "protocols/xx-hotkey-v1.xml");
