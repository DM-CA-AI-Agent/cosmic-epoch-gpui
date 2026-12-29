// SPDX-License-Identifier: MPL-2.0

//! The applications described by desktop entries. The field handling follows
//! libcosmic's `DesktopEntryData` (MPL-2.0).

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use freedesktop_desktop_entry::{DesktopEntry, Iter, PathSource, default_paths};
use futures::{Stream, StreamExt, channel::mpsc};
use notify::{EventKind, RecursiveMode, Watcher};

/// An extra command an application offers, such as "New Window".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub name: String,
    pub exec: String,
}

/// Where an application was installed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The user's own data directory.
    Local,
    System,
    Flatpak,
    Snap,
    Nix,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Application {
    pub id: String,
    pub name: String,
    /// An icon theme name, or the path of an image.
    pub icon: String,
    pub exec: Option<String>,
    pub categories: Vec<String>,
    pub actions: Vec<Action>,
    /// The desktop entry this was read from.
    pub path: Option<PathBuf>,
    pub working_directory: Option<String>,
    pub terminal: bool,
    pub prefers_dgpu: bool,
    /// Offers no second window.
    pub single_main_window: bool,
}

impl Application {
    pub fn from_entry(entry: &DesktopEntry, locales: &[String]) -> Self {
        let actions = entry
            .actions()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|action| {
                let name = entry.action_entry_localized(action, "Name", locales)?;
                let exec = entry.action_entry(action, "Exec")?;
                Some(Action {
                    name: name.into_owned(),
                    exec: exec.to_string(),
                })
            })
            .collect();
        Self {
            id: entry.appid.to_string(),
            name: entry
                .name(locales)
                .unwrap_or(Cow::Borrowed(&entry.appid))
                .into_owned(),
            icon: entry.icon().unwrap_or(&entry.appid).to_string(),
            exec: entry.exec().map(str::to_string),
            categories: entry
                .categories()
                .unwrap_or_default()
                .into_iter()
                .filter(|category| !category.is_empty())
                .map(str::to_string)
                .collect(),
            actions,
            path: Some(entry.path.clone()),
            working_directory: entry.path().map(str::to_string),
            terminal: entry.terminal(),
            prefers_dgpu: entry.prefers_non_default_gpu(),
            single_main_window: entry.single_main_window(),
        }
    }

    /// `None` if the entry is somewhere with no known meaning.
    pub fn source(&self) -> Option<Source> {
        Some(match PathSource::guess_from(self.path.as_deref()?) {
            PathSource::Local | PathSource::LocalDesktop => Source::Local,
            PathSource::System | PathSource::SystemLocal => Source::System,
            PathSource::LocalFlatpak | PathSource::SystemFlatpak => Source::Flatpak,
            PathSource::SystemSnap => Source::Snap,
            PathSource::Nix | PathSource::LocalNix => Source::Nix,
            PathSource::Other(_) => return None,
        })
    }

    /// Reads one desktop file.
    pub fn load(path: &Path, locales: &[String]) -> Option<Self> {
        let entry = DesktopEntry::from_path(path.to_path_buf(), Some(locales)).ok()?;
        Some(Self::from_entry(&entry, locales))
    }
}

/// Whether menus on `desktop` should list this entry.
fn listed(entry: &DesktopEntry, desktop: Option<&str>) -> bool {
    !entry.hidden()
        && !entry.no_display()
        && desktop
            .zip(entry.only_show_in())
            .is_none_or(|(desktop, only)| only.contains(&desktop))
        && desktop
            .zip(entry.not_show_in())
            .is_none_or(|(desktop, not)| !not.contains(&desktop))
}

fn load_from(
    paths: impl Iterator<Item = PathBuf>,
    locales: &[String],
    desktop: Option<&str>,
) -> Vec<Application> {
    let mut seen = HashSet::new();
    paths
        .filter_map(|path| DesktopEntry::from_path(path, Some(locales)).ok())
        // The first entry with an id overrides the rest, even when it hides it.
        .filter(|entry| seen.insert(entry.appid.to_string()))
        .filter(|entry| listed(entry, desktop))
        .map(|entry| Application::from_entry(&entry, locales))
        .collect()
}

/// Every application that menus on `desktop` should list. This reads many
/// files, so call it off the UI thread.
pub fn load(locales: &[String], desktop: Option<&str>) -> Vec<Application> {
    load_from(Iter::new(default_paths()), locales, desktop)
}

/// Yields when desktop entries are added, changed or removed. Changes that
/// arrive before the last one was taken are merged.
pub fn watch() -> impl Stream<Item = ()> {
    let (mut sender, receiver) = mpsc::channel(0);
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|event| {
            matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
            )
        }) {
            // A full channel already holds a change that has not been seen.
            sender.try_send(()).ok();
        }
    });
    let watcher = match watcher {
        Ok(mut watcher) => {
            for path in default_paths() {
                // Not every data directory exists.
                watcher.watch(&path, RecursiveMode::Recursive).ok();
            }
            Some(watcher)
        }
        Err(error) => {
            log::warn!("cannot watch for new applications: {error}");
            None
        }
    };
    // The watcher stops when dropped, so the stream holds it.
    receiver.map(move |()| {
        let _watcher = &watcher;
    })
}

impl cosmic_launch::Executable for Application {
    fn name(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.name)
    }

    fn appid(&self) -> Option<&str> {
        Some(&self.id)
    }

    fn exec(&self, action: Option<&str>) -> &str {
        match action {
            None => self.exec.as_deref().unwrap_or_default(),
            Some(action) => self
                .actions
                .iter()
                .find(|candidate| candidate.name == action)
                .map_or("", |action| &action.exec),
        }
    }

    fn path(&self) -> Option<&str> {
        self.path.as_deref().and_then(Path::to_str)
    }

    fn working_directory(&self) -> Option<&str> {
        self.working_directory.as_deref()
    }

    fn is_terminal(&self) -> bool {
        self.terminal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(directory: &Path, name: &str, body: &str) -> PathBuf {
        let path = directory.join(name);
        std::fs::write(&path, format!("[Desktop Entry]\nType=Application\n{body}")).unwrap();
        path
    }

    #[test]
    fn hidden_overrides_and_other_desktops_are_left_out() {
        let root = std::env::temp_dir().join(format!("apps-{}", std::process::id()));
        let (user, system) = (root.join("user"), root.join("system"));
        std::fs::create_dir_all(&user).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        let paths = [
            write(&user, "a.desktop", "Name=Removed\nNoDisplay=true\n"),
            write(&system, "a.desktop", "Name=A\nExec=a\n"),
            write(&system, "b.desktop", "Name=B\nExec=b\nOnlyShowIn=GNOME;\n"),
            write(
                &system,
                "c.desktop",
                "Name=C\nExec=c %F\nCategories=Office;\nActions=new;\n\n\
                 [Desktop Action new]\nName=New\nExec=c --new\n",
            ),
        ];
        let apps = load_from(paths.into_iter(), &[], Some("COSMIC"));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(apps.len(), 1);
        let c = &apps[0];
        assert_eq!((c.name.as_str(), c.icon.as_str()), ("C", "c"));
        assert_eq!(c.categories, ["Office"]);
        assert_eq!(cosmic_launch::Executable::exec(c, Some("New")), "c --new");
    }
}
