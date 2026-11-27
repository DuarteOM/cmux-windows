//! Terminal backend for cmux-windows: a PTY session (Windows ConPTY via
//! portable-pty) driving a terminal grid (alacritty_terminal).

pub mod grid;
pub mod pty;
