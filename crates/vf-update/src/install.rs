use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    AppImage(PathBuf),
    MacApp(PathBuf),
    Windows,
    ByHand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    Restart,
    Quit,
}
