//! What both builds of EvPlayer have in common, once: the native player for Windows (native/)
//! and the Tauri one for Linux and Android (src-tauri/). Nothing here knows of a window or a
//! page: files, sound over HTTP, the services' sign-ins, Discord, Last.fm.

pub mod discord;
pub mod identity;
pub mod lastfm;
pub mod leftovers;
pub mod library;
pub mod media_server;
pub mod migrate;
pub mod offline;
pub mod proxy;
pub mod services;
pub mod userproxy;
