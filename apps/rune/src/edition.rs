//! Which build this is. The sample build is the plain one; `--features live` makes PSA Live, the
//! build for real data (#130), which keeps the folder names of the
//! PSA Live that came before it, where real data already is.

use psa_server::psa_store::data_dir_named;
use std::path::PathBuf;

/// PSA Live: never any sample data.
pub const LIVE: bool = cfg!(feature = "live");
/// The window's title.
pub const TITLE: &str = if LIVE { "PSA Live" } else { "Uan PSA (sample)" };
/// The documents folder's name inside Documents. The sample build keeps apart from PSA Live's.
pub const DOCUMENTS: &str = if LIVE { "PSA Live" } else { "PSA Sample" };

/// Names PSA Live's settings folder. Changing it would leave existing settings and keys behind.
const LIVE_IDENTIFIER: &str = "tech.psa.live";

pub struct Folders {
    /// The data file and what the server keeps beside it.
    pub data: PathBuf,
    /// This computer's settings: team.json, its key, the servers it trusts, the server folder used
    /// when sharing, the documents folder choice.
    pub config: PathBuf,
}

/// PSA Live: its two folders (`PSA_DATA` replaces the
/// data folder only). The sample build: one folder of its own.
pub fn folders() -> Folders {
    #[cfg(test)]
    if let Some(data) = test_dir() {
        return Folders { config: data.clone(), data };
    }
    if LIVE {
        let data = data_dir_named("PSA-Live");
        let config = dirs::config_dir().map(|d| d.join(LIVE_IDENTIFIER)).unwrap_or_else(|| data.join(".settings"));
        Folders { data, config }
    } else {
        // Not `data_dir_named`: that follows `PSA_DATA`, which may point at real records.
        let data = std::env::var_os("PSA_SAMPLE_DATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("PSA-Sample"));
        Folders { config: data.clone(), data }
    }
}

#[cfg(test)]
thread_local! {
    static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Where the app opened on this thread keeps everything: each test has its own thread and folder.
#[cfg(test)]
pub fn use_test_dir(dir: PathBuf) {
    TEST_DIR.set(Some(dir));
}

#[cfg(test)]
pub fn test_dir() -> Option<PathBuf> {
    TEST_DIR.with_borrow(Clone::clone)
}

/// A test may open the app on the folder it made (`use_test_dir`), or, in a process of its own
/// whose home is a temporary folder (`PSA_SAMPLE_TEST_ROOT`), on folders inside that.
#[cfg(test)]
pub fn may_open(folders: &Folders) -> bool {
    test_dir().is_some() || std::env::var_os("PSA_SAMPLE_TEST_ROOT").is_some_and(|root| folders.data.starts_with(&root) && folders.config.starts_with(&root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_keeps_its_folders_and_name() {
        assert_eq!(LIVE_IDENTIFIER, "tech.psa.live");
        if LIVE {
            assert_eq!(TITLE, "PSA Live");
            let f = folders();
            assert!(f.config.ends_with("tech.psa.live"));
            assert!(std::env::var_os("PSA_DATA").is_some() || f.data.ends_with("PSA-Live"));
        }
    }
}
