//! An inventory token only opens a review. A short-lived, single-use plan binds the
//! observed entry to a native installation. Verification is separate from the request.
use super::apps::{self, Candidate};
use super::apps_actions::{AppActions, CareRelatedOutcome, CareRelatedReview};
#[cfg(target_os = "macos")]
use super::bundle::Package;
#[cfg(any(windows, target_os = "linux"))]
use super::packages::Package;
use crate::Broker;
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use ts_rs::TS;

const CONFIRM: Duration = Duration::from_secs(300);
const REVIEW: Duration = Duration::from_secs(3_600);
const MAX_REVIEWS: usize = 16;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareAppReview {
    plan: String,
    name: String,
    method: &'static str,
    detail: String,
    state: &'static str,
    leftovers: bool,
    /// The app has an identifier, so its own files can be reviewed.
    related: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareAppBatchOutcome {
    plan: String,
    name: String,
    state: &'static str,
}

fn resolve(app: &Candidate) -> Option<Package> {
    #[cfg(target_os = "macos")]
    {
        if app.source != "Applications" {
            return None;
        }
        Package::resolve(&app.name, app.account)
    }
    #[cfg(windows)]
    {
        if !matches!(
            app.source,
            "Installed Apps registrations" | "Installed Apps registrations (32-bit)"
        ) {
            return None;
        }
        Package::resolve(&app.name).filter(|package| package.account() == app.account)
    }
    #[cfg(target_os = "linux")]
    {
        if app.source != "Flatpak" || !app.account {
            return None;
        }
        Package::resolve(&app.name)
    }
}

/// The identifier that the app itself declares. Windows apps have none for their data.
fn owner_id(app: &Candidate) -> Option<String> {
    #[cfg(target_os = "macos")]
    let id = {
        if app.source != "Applications" {
            return None;
        }
        let root = if app.account {
            std::env::home_dir()?.join("Applications")
        } else {
            "/Applications".into()
        };
        super::installed::read_bundle_id(&root.join(format!("{}.app", app.name)))
    };
    #[cfg(target_os = "linux")]
    let id = (app.source == "Flatpak").then(|| app.name.clone());
    #[cfg(windows)]
    let id: Option<String> = {
        let _ = app;
        None
    };
    id.filter(|id| super::installed::valid_owner_id(id))
}

/// Several apps can go at once only when nothing is lost for good: Trash on a Mac, and
/// Flatpaks that keep their data. An uninstaller always gets its own typed confirmation.
fn batchable(method: &str) -> bool {
    matches!(method, "trash" | "flatpak")
}

fn expired() -> FfError {
    FfError::invalid("check the app again before continuing")
}

#[derive(Clone)]
struct Entry {
    start: Instant,
    token: String,
    app: Candidate,
    package: Option<Package>,
    /// Read at review time, because the app is gone when its files are reviewed.
    owner_id: Option<String>,
    used: bool,
    verified: bool,
}

fn confirm_once(used: &mut bool, elapsed: Duration, expected: &str, typed: &str) -> Result<()> {
    if *used || elapsed >= CONFIRM || expected.is_empty() || expected != typed {
        return Err(expired());
    }
    *used = true;
    Ok(())
}

impl Entry {
    fn view(&self, plan: &str, state: &'static str) -> CareAppReview {
        let method = match &self.package {
            None if cfg!(target_os = "macos") && self.app.source == "Applications" => "finder",
            None => "manual",
            #[cfg(windows)]
            Some(package) => package.method(),
            #[cfg(not(windows))]
            Some(_) if cfg!(target_os = "macos") => "trash",
            #[cfg(not(windows))]
            Some(_) => "flatpak",
        };
        CareAppReview {
            plan: plan.to_owned(),
            name: self.app.name.clone(),
            method,
            detail: self
                .package
                .as_ref()
                .map_or_else(|| self.app.source.into(), Package::detail),
            state,
            // An exact user Flatpak ID is a namespace attested by the local
            // package manager. A desktop file with the same name is not.
            leftovers: state == "absent"
                && (super::cleanup::known_label(&self.app.name)
                    || (cfg!(target_os = "linux")
                        && self.app.source == "Flatpak"
                        && self.app.account
                        && self.package.is_some())),
            related: self.owner_id.is_some(),
        }
    }

    fn take(&mut self, confirmation: &str) -> Result<()> {
        if self.package.is_none() {
            return Err(expired());
        }
        // A reversible Finder Trash request confirms the displayed name by
        // button. Irreversible uninstallers require exact text entry in the UI.
        // Both pass through the same broker check and single-use guard.
        confirm_once(&mut self.used, self.start.elapsed(), &self.app.name, confirmation)
    }

    fn observation(&self) -> &'static str {
        let scan = apps::inventory();
        let package = self.package.as_ref().map_or(Some(false), Package::present);
        if scan.contains(&self.app.name) || package == Some(true) {
            "present"
        } else if scan.absent(&self.app.name) && package == Some(false) {
            "absent"
        } else {
            "unknown"
        }
    }
}

#[derive(Default)]
pub(crate) struct Reviews {
    plans: Mutex<HashMap<String, Entry>>,
    changes: Mutex<()>,
    pub(crate) actions: AppActions,
    pub(crate) login: super::login::LoginItems,
}

impl Reviews {
    fn plans(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        let mut plans = self.plans.lock().unwrap_or_else(|e| e.into_inner());
        plans.retain(|_, entry| entry.start.elapsed() <= REVIEW);
        plans
    }

    pub(crate) fn review(&self, token: &str) -> Result<CareAppReview> {
        if token.len() != 16 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(expired());
        }
        let app = apps::inventory().candidate(token).ok_or_else(expired)?;
        let package = resolve(&app);
        let owner_id = owner_id(&app);
        let entry = Entry {
            start: Instant::now(),
            token: token.to_owned(),
            app,
            package,
            owner_id,
            used: false,
            verified: false,
        };
        let mut plans = self.plans();
        if plans.len() >= MAX_REVIEWS {
            return Err(FfError::invalid("close a review first"));
        }
        let plan = ff_jobs::id();
        let view = entry.view(&plan, "ready");
        plans.insert(plan, entry);
        Ok(view)
    }

    pub(crate) fn remove(&self, broker: &Broker, plan: &str, confirmation: &str) -> Result<CareAppReview> {
        let _guard = self.changes.try_lock().map_err(|_| expired())?;
        if broker.busy() != 0 {
            return Err(FfError::invalid("wait for current work to finish"));
        }
        let entry = {
            let mut plans = self.plans();
            let entry = plans.get_mut(plan).ok_or_else(expired)?;
            entry.take(confirmation)?;
            entry.clone()
        };
        let package = entry.package.as_ref().ok_or_else(expired)?;
        if apps::inventory().candidate(&entry.token).as_ref() != Some(&entry.app)
            || resolve(&entry.app).as_ref() != Some(package)
            || !self.plans().contains_key(plan)
        {
            return Err(expired());
        }
        let accepted = package.remove()?;
        #[cfg(windows)]
        if !accepted {
            // Windows did not start it, for example because it needs an administrator.
            broker.shell.manage_apps(false)?;
            return Ok(entry.view(plan, "settings"));
        }
        Ok(entry.view(plan, if accepted { "requested" } else { "unknown" }))
    }

    pub(crate) fn verify(&self, plan: &str) -> Result<CareAppReview> {
        let _guard = self.changes.try_lock().map_err(|_| expired())?;
        let entry = self.plans().get(plan).cloned().ok_or_else(expired)?;
        let state = entry.observation();
        let mut plans = self.plans();
        let current = plans.get_mut(plan).ok_or_else(expired)?;
        current.verified = state == "absent";
        // Never allow an older confirmation to remove a reinstalled app.
        current.used = true;
        Ok(current.view(plan, state))
    }

    pub(crate) fn removed_label(&self, plan: &str) -> Result<String> {
        if !self.plans().get(plan).is_some_and(|e| e.verified) {
            return Err(expired());
        }
        let checked = self.verify(plan)?;
        if !checked.leftovers {
            return Err(expired());
        }
        Ok(checked.name)
    }

    pub(crate) fn batch_remove(
        &self,
        broker: &Broker,
        plan_ids: &[String],
        confirmation: &str,
    ) -> Result<Vec<CareAppBatchOutcome>> {
        if plan_ids.is_empty() || plan_ids.len() > MAX_REVIEWS || confirmation != "REMOVE" {
            return Err(expired());
        }
        let mut seen = std::collections::HashSet::new();
        if plan_ids.iter().any(|p| !seen.insert(p)) {
            return Err(expired());
        }
        let mut outcomes = Vec::with_capacity(plan_ids.len());
        for plan in plan_ids {
            let name = self
                .plans()
                .get(plan)
                .filter(|e| batchable(e.view(plan, "ready").method))
                .map(|e| e.app.name.clone());
            let Some(name) = name else {
                outcomes.push(CareAppBatchOutcome {
                    plan: plan.clone(),
                    name: String::new(),
                    state: "unknown",
                });
                continue;
            };
            match self.remove(broker, plan, &name) {
                Ok(view) => outcomes.push(CareAppBatchOutcome {
                    plan: plan.clone(),
                    name: view.name,
                    state: view.state,
                }),
                Err(_) => outcomes.push(CareAppBatchOutcome {
                    plan: plan.clone(),
                    name,
                    state: "unknown",
                }),
            }
        }
        Ok(outcomes)
    }

    /// Files of an app are reviewed after it was removed, or to reset an app that is still here.
    fn related_entry(&self, plan: &str, reset: bool) -> Result<(String, String)> {
        let entry = self.plans().get(plan).cloned().ok_or_else(expired)?;
        let state = entry.observation();
        let owner_id = entry.owner_id.ok_or_else(expired)?;
        if state != if reset { "present" } else { "absent" } {
            return Err(expired());
        }
        Ok((entry.app.name, owner_id))
    }

    pub(crate) fn related(&self, plan: &str, reset: bool) -> Result<CareRelatedReview> {
        let (name, owner_id) = self.related_entry(plan, reset)?;
        self.actions.preview_related(&name, &owner_id, plan, reset)
    }

    pub(crate) fn trash_related(&self, plan: &str, items: &[String]) -> Result<Vec<CareRelatedOutcome>> {
        let _guard = self.changes.try_lock().map_err(|_| expired())?;
        let plan = self.actions.take_related(plan)?;
        // The app may have been installed again, or removed, since the files were reviewed.
        let (_, owner_id) = self.related_entry(&plan.review, plan.reset)?;
        if owner_id != plan.owner_id {
            return Err(expired());
        }
        AppActions::trash_related(&plan, items)
    }

    pub(crate) fn dismiss(&self, plan: &str) {
        self.plans().remove(plan);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_fresh_matching_confirmation_can_be_used_once() {
        let mut used = false;
        assert!(confirm_once(&mut used, Duration::ZERO, "Example", "example").is_err());
        assert!(confirm_once(&mut used, CONFIRM, "Example", "Example").is_err());
        assert!(!used);
        assert!(confirm_once(&mut used, Duration::ZERO, "Example", "Example").is_ok());
        assert!(confirm_once(&mut used, Duration::ZERO, "Example", "Example").is_err());
    }

    #[test]
    fn arbitrary_or_forgotten_plans_never_grant_access_to_an_app_or_its_data() {
        let reviews = Reviews::default();
        assert!(reviews.review("../Example.app").is_err());
        assert!(reviews.verify("unknown").is_err());
        assert!(reviews.removed_label("unknown").is_err());
        assert!(reviews.related("unknown", false).is_err());
        assert!(reviews.related("com.example.Studio", true).is_err());
        assert!(reviews.trash_related("unknown", &["any".into()]).is_err());
    }

    #[test]
    fn only_removals_that_can_be_undone_or_keep_data_go_together() {
        assert!(batchable("trash") && batchable("flatpak"));
        for method in ["msi", "uninstaller", "finder", "manual"] {
            assert!(!batchable(method));
        }
    }
}
