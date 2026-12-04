use std::io;

use thiserror::Error;

#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum ProfileError {
    #[error("secret URL is invalid")]
    InvalidUrl,
    #[error("profile name is invalid")]
    InvalidName,
    #[error("profile {0} is invalid")]
    InvalidValue(&'static str),
    #[error("VLESS source is invalid")]
    InvalidVless,
    #[error("VLESS option is not supported")]
    UnsupportedVless,
    #[error("profile names must be unique")]
    DuplicateName,
    #[error("profile contains a dangling reference")]
    DanglingReference,
    #[error("MATCH must be the final profile rule when present")]
    MissingTerminalMatch,
    #[error("selected kernel does not support {0}")]
    UnsupportedKernelFeature(&'static str),
    #[error("could not serialize {0} configuration")]
    Serialization(&'static str),
}

#[derive(Debug, Error)]
pub enum WriteError {
    #[error("generated profile file name is invalid")]
    InvalidFileName,
    #[error("profile runtime directory path is invalid")]
    InvalidRuntimePath,
    #[error("profile runtime directory cannot be a symlink")]
    RuntimeDirSymlink,
    #[error("profile runtime path must be a directory")]
    RuntimeDirNotDirectory,
    #[error("generated profile path cannot be a symlink")]
    FinalPathSymlink,
    #[error("generated profile path must be a regular file")]
    FinalPathNotFile,
    #[error("private profile write failed: {0}")]
    Io(#[source] io::Error),
}
