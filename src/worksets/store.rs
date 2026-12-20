use crate::session;
use std::{fs, io, path::Path};

const MAX: usize = 20;

pub(super) fn clean(input: &str) -> String {
    input
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

#[derive(Default)]
pub(super) struct Sets(Vec<(String, String)>);

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

impl Sets {
    pub fn read(path: &Path) -> io::Result<Self> {
        let data = match fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            other => other?,
        };
        let sets = Self(serde_json::from_str(&data)?);
        if sets.0.len() > MAX
            || sets.0.iter().enumerate().any(|(i, (name, _))| {
                name.is_empty() || clean(name) != *name || sets.index(name) != Some(i)
            })
        {
            return Err(invalid());
        }
        Ok(sets)
    }
    pub fn write(&self, path: &Path) -> io::Result<()> {
        session::save(path, &serde_json::to_string(&self.0)?)
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(n, _)| n.as_str())
    }
    fn index(&self, name: &str) -> Option<usize> {
        self.names().position(|s| s == name)
    }
    pub fn contains(&self, name: &str) -> bool {
        self.index(name).is_some()
    }
    pub fn full(&self) -> bool {
        self.0.len() >= MAX
    }
    pub fn windows(&self, name: &str) -> io::Result<Vec<session::Window>> {
        let i = self.index(name).ok_or_else(invalid)?;
        session::parse_set(&self.0[i].1).ok_or_else(invalid)
    }
    pub fn save(&mut self, name: String, data: String, overwrite: bool) -> io::Result<()> {
        if name.is_empty() || clean(&name) != name || session::parse_set(&data).is_none() {
            return Err(invalid());
        }
        if let Some(i) = self.index(&name) {
            if !overwrite {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            self.0.remove(i);
        } else if self.full() {
            return Err(invalid());
        }
        self.0.insert(0, (name, data));
        Ok(())
    }
    pub fn rename(&mut self, old: &str, new: String) -> io::Result<()> {
        if new.is_empty() || clean(&new) != new || self.contains(&new) {
            return Err(invalid());
        }
        let i = self.index(old).ok_or_else(invalid)?;
        self.0[i].0 = new;
        Ok(())
    }
    pub fn delete(&mut self, name: &str) -> io::Result<()> {
        let i = self.index(name).ok_or_else(invalid)?;
        self.0.remove(i);
        Ok(())
    }
}
