#[cfg(feature = "comparison")]
use std::process::ExitCode;
use std::{error::Error, fs, io::Write, path::Path};

#[cfg(feature = "git2")]
mod git2_backend;
#[cfg(feature = "comparison")]
mod gix_backend;
#[cfg(feature = "comparison")]
mod grit_backend;
#[cfg(feature = "comparison")]
mod index_trial;
#[cfg(all(test, feature = "comparison"))]
mod layout_benchmark;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const MARKER: &str = ".wide-git-backend-trial";
const MANIFEST: &str = "project.json";
const FIVE: &str = "chapters/chapter-five.json";
const SIX: &str = "chapters/chapter-six.json";

#[derive(PartialEq, Eq)]
struct Snapshot {
    manifest: Vec<u8>,
    five: Vec<u8>,
    six: Vec<u8>,
}

trait Backend {
    fn init(root: &Path) -> Result<()>;
    fn head(root: &Path) -> Result<Option<String>>;
    fn prepare(root: &Path, snapshot: &Snapshot, base: Option<&str>) -> Result<String>;
    fn publish(root: &Path, expected: Option<&str>, next: &str) -> Result<()>;
    fn read(root: &Path, commit: &str) -> Result<Snapshot>;
}

fn sample(name: &str) -> Result<Snapshot> {
    let (heading, order) = match name {
        "initial" => ("Original heading", ["chapter-five", "chapter-six"]),
        "edited" => ("Edited heading", ["chapter-six", "chapter-five"]),
        "alternate" => ("Alternate heading", ["chapter-five", "chapter-six"]),
        _ => return Err("unknown generated snapshot".into()),
    };
    let [first, second] = order;
    let manifest = format!(
        "{{\"chapters\":[{{\"id\":\"{first}\",\"path\":\"chapters/{first}.json\"}},{{\"id\":\"{second}\",\"path\":\"chapters/{second}.json\"}}]}}\n"
    );
    let five = format!(
        "{{\"type\":\"doc\",\"content\":[{{\"type\":\"heading\",\"attrs\":{{\"level\":2}},\"content\":[{{\"type\":\"text\",\"text\":\"{heading}\"}}]}}]}}\n"
    );
    Ok(Snapshot {
        manifest: manifest.into_bytes(),
        five: five.into_bytes(),
        six: b"{\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\"}]}\n".to_vec(),
    })
}

fn refresh_file(root: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let destination = root.join(name);
    let temporary = destination.with_extension("json.wide-tmp");
    let mut file = fs::File::create_new(&temporary)?;
    let result = file.write_all(bytes);
    drop(file);
    let result = result.and_then(|()| fs::rename(&temporary, destination));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    Ok(())
}

fn write_visible(root: &Path, snapshot: &Snapshot) -> Result<()> {
    fs::create_dir_all(root.join("chapters"))?;
    refresh_file(root, FIVE, &snapshot.five)?;
    refresh_file(root, SIX, &snapshot.six)?;
    refresh_file(root, MANIFEST, &snapshot.manifest)
}

fn initialize<B: Backend>(root: &Path) -> Result<()> {
    fs::create_dir(root)?;
    B::init(root)?;
    fs::write(root.join(MARKER), [])?;
    Ok(())
}

fn require_generated(root: &Path) -> Result<()> {
    if !root.join(MARKER).is_file() {
        return Err("expected a generated trial repository".into());
    }
    Ok(())
}

/// Create a fresh generated sample and save the changed heading and outline.
#[cfg(feature = "git2")]
pub fn package_save(root: &Path) -> Result<()> {
    use git2_backend::Adapter;

    initialize::<Adapter>(root)?;
    let initial = sample("initial")?;
    let base = Adapter::prepare(root, &initial, None)?;
    Adapter::publish(root, None, &base)?;
    write_visible(root, &initial)?;

    let edited = sample("edited")?;
    let next = Adapter::prepare(root, &edited, Some(&base))?;
    Adapter::publish(root, Some(&base), &next)?;
    write_visible(root, &edited)?;
    Ok(())
}

/// Check the saved commit, its parent, and the visible files in a fresh process.
#[cfg(feature = "git2")]
pub fn package_reopen(root: &Path) -> Result<()> {
    use git2_backend::Adapter;

    require_generated(root)?;
    let commit = Adapter::head(root)?.ok_or("branch is unborn")?;
    let edited = Adapter::read(root, &commit)?;
    if edited != sample("edited")? {
        return Err("saved commit did not contain the edited snapshot".into());
    }
    let parent = git2_backend::only_parent(root, &commit)?;
    if Adapter::read(root, &parent)? != sample("initial")? {
        return Err("parent commit did not contain the original snapshot".into());
    }
    for (name, expected) in [
        (MANIFEST, edited.manifest),
        (FIVE, edited.five),
        (SIX, edited.six),
    ] {
        if fs::read(root.join(name))? != expected {
            return Err(format!("visible {name} differed from the saved commit").into());
        }
    }
    Ok(())
}

#[cfg(feature = "comparison")]
fn base(value: &str) -> Option<&str> {
    (value != "unborn").then_some(value)
}

#[cfg(feature = "comparison")]
fn save<B: Backend>(root: &Path, expected: &str, name: &str, stop: bool) -> Result<ExitCode> {
    let snapshot = sample(name)?;
    let expected = base(expected);
    let next = B::prepare(root, &snapshot, expected)?;
    if stop {
        return Ok(ExitCode::from(42));
    }
    B::publish(root, expected, &next)?;
    println!("{next}");
    if let Err(error) = write_visible(root, &snapshot) {
        eprintln!("Committed, but visible files are out of date: {error}");
        return Ok(ExitCode::from(43));
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(feature = "comparison")]
fn run<B: Backend>(root: &Path, args: &[&str]) -> Result<ExitCode> {
    if args == ["init"] {
        initialize::<B>(root)?;
        return save::<B>(root, "unborn", "initial", false);
    }
    require_generated(root)?;
    match args {
        ["head"] => println!("{}", B::head(root)?.ok_or("branch is unborn")?),
        ["save", expected, name] => return save::<B>(root, expected, name, false),
        ["stop-before-publish", expected, name] => return save::<B>(root, expected, name, true),
        ["prepare", expected, name] => {
            let snapshot = sample(name)?;
            println!("{}", B::prepare(root, &snapshot, base(expected))?);
        }
        ["publish", expected, next] => B::publish(root, base(expected), next)?,
        ["export", commit, destination] => {
            let snapshot = B::read(root, commit)?;
            let destination = Path::new(destination);
            fs::create_dir(destination)?;
            write_visible(destination, &snapshot)?;
        }
        _ => return Err("unknown trial command or arguments".into()),
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(feature = "comparison")]
pub fn compare(backend: &str, root: &Path, commands: &[&str]) -> Result<ExitCode> {
    match backend {
        "git2" => match commands {
            ["publish-with-index", expected, next] => {
                require_generated(root)?;
                index_trial::publish(root, expected, next)
            }
            _ => run::<git2_backend::Adapter>(root, commands),
        },
        "gix" => run::<gix_backend::Adapter>(root, commands),
        "grit" => run::<grit_backend::Adapter>(root, commands),
        _ => Err("unknown backend (expected git2, gix, or grit)".into()),
    }
}
