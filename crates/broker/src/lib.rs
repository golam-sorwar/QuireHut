//! The trusted side of the application: file access, sessions, jobs and settings.
//! The interface sends `Command`s holding opaque handles and never sees a path.
mod capture;
mod command;
mod film;
mod history;
mod last_tabs;
mod linked_data;
mod local;
mod markdown;
mod notebook_watch;
mod places;
mod print;
mod publish;
mod recovery;
mod settings;
mod sheet;
mod store;
mod system_care;
mod unfinished;
mod watch;

pub use command::{Command, Compared, ComparedSide, Event, Reply, Saved, ScratchPlace};
pub use ff_export::{files::natural, Identity};
pub use film::OpenedFilmProject;
pub use history::{HistoryItem, Visit};
pub use last_tabs::{EarlierTab, LastTabsAsk, OpenTab};
pub use linked_data::LinkedDataAsk;
pub use markdown::{MarkdownAsk, MarkdownChange, MarkdownFile, MarkdownOpened, MarkdownReply, MarkdownSaved};
pub use places::{FilePlaces, FileRefStatus, PlaceReview, ReadingPlace};
pub use publish::{MarkdownFormat, MarkdownStage, MarkdownStaged, Publishing};
pub use recovery::{
    work::{PageWork, WorkKept, WorkKind},
    Unsaved,
};
pub use settings::{Motion, SavedRecipe, Settings, Theme, WatchRule};
pub use store::{Broker, Work};
#[doc(hidden)]
pub use system_care::activity::pretend_programs;
pub use system_care::cleanup::{care_answer, CareProgram, CareQuestion};
pub use system_care::monitor::{CareMonitorSettings, CareMonitorStatus};
pub use unfinished::Unfinished;

use std::path::{Path, PathBuf};

/// The only address the application can open, and only when the person activates the credit in the sidebar.
pub const WEBSITE: &str = "https://golamsorwar.com/";

/// What the surrounding application provides: native dialogs and the desktop.
pub trait Shell: Send + Sync {
    fn pick_files(&self, many: bool, extensions: &[&str]) -> Vec<PathBuf>;
    fn pick_folder(&self) -> Option<PathBuf>;
    /// The dialog itself confirms overwriting an existing file.
    fn pick_save(&self, name: &str) -> Option<PathBuf>;
    fn open(&self, path: &Path) -> std::io::Result<()>;
    fn reveal(&self, path: &Path) -> std::io::Result<()>;
    /// A fixed system destination. The caller cannot supply a path, URL or uninstaller.
    fn open_trash(&self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn folder_settings(&self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn access_settings(&self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn storage_settings(&self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn privacy_settings(&self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn manage_apps(&self, _startup: bool) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Opens [`WEBSITE`] in the default browser. It takes no address, so no other one can be asked for.
    fn open_website(&self) -> std::io::Result<()>;
    /// RGBA pixels of a picture on the clipboard.
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)>;
    /// Puts RGBA pixels on the clipboard.
    fn copy_picture(&self, _width: u32, _height: u32, _pixels: Vec<u8>) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Puts a file on the clipboard, as copying it in a folder does.
    fn copy_file(&self, _path: &Path) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn remind(&self, _desktop_id: i32) -> DesktopAlert {
        DesktopAlert::Unavailable
    }
    /// Generic, privacy-safe notification for Computer Care (never includes file names or paths).
    fn care_notify(&self, _summary: &str) {}
    fn emit(&self, event: Event);
}

/// Fixed locations chosen by the application, not by the interface.
pub struct Places {
    pub worker: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
    pub version: String,
}
mod preview;
pub use preview::Preview;
mod notebook;
pub use notebook::NotebookAsk;
mod reminders;
pub use reminders::{DesktopAlert, RemindersAsk};
mod office_preview;
mod word_draft;
pub use office_preview::OfficePreviewAsk;
mod api_history;
pub use api_history::{ApiAttempt, ApiHistorySource};
mod api_studio;
pub use api_studio::ApiStudioAsk;

mod api_transfer;
pub use api_transfer::{ApiBody, ApiOperation, ApiSink, ApiUpload};
pub use ff_mail::local_client::Redactor as ApiRedactor;
