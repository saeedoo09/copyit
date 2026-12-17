//! copyIT's entries in the new right-click menu of Windows 11.
//!
//! Explorer loads this DLL through copyIT's sparse package (see
//! `packaging/shell`) and asks each command for its title, icon and state.
//! Choosing one starts `copyit.exe` from the same folder with the same
//! arguments the classic menu uses. Windows only accepts the package when it
//! is signed; until then the classic menu ("Show more options") is used.

#[cfg(windows)]
mod shell;
