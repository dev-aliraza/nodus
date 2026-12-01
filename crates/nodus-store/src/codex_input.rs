//! Pass a prompt to the Codex adapter without shell quoting, OS argument
//! limits or the line-length limit of a canonical PTY.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use uuid::Uuid;

pub fn create_directory(directory: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(directory)
}

pub fn save(directory: &Path, prompt: &str) -> io::Result<Uuid> {
    create_directory(directory)?;
    let id = Uuid::new_v4();
    let path = directory.join(format!("input-{id}"));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    if let Err(err) = file.write_all(prompt.as_bytes()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(err);
    }
    Ok(id)
}

pub fn take(directory: &Path, id: Uuid) -> io::Result<String> {
    let path = directory.join(format!("input-{id}"));
    let prompt = fs::read_to_string(&path)?;
    fs::remove_file(path)?;
    Ok(prompt)
}

/// A running adapter reads this at each turn boundary, including queued turns.
pub fn choice(directory: &Path) -> io::Result<Option<nodus_domain::CodexChoice>> {
    match fs::File::open(directory.join("choice.json")) {
        Ok(file) => Ok(Some(serde_json::from_reader(file)?)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

pub fn set_choice(directory: &Path, choice: &nodus_domain::CodexChoice) -> io::Result<()> {
    create_directory(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(&mut file, choice)?;
    file.persist(directory.join("choice.json"))?;
    Ok(())
}
