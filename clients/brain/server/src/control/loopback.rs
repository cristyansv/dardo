//! A port of this computer, for a system without sockets in its file system.
//! Every user of the computer can connect to it, so a request shows a token
//! from a file that only this one can read.

use std::fs;
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

use freefall_protocol::owner::random_hex;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};

use super::FOLDER;

#[derive(Serialize, Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
}

pub struct Door {
    listener: TcpListener,
    token: String,
    file: PathBuf,
}

impl Door {
    pub async fn open(home: &Path, port: u16) -> io::Result<Door> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let door = Door {
            token: random_hex().map_err(io::Error::other)?,
            file: path(home, port),
            listener,
        };
        let endpoint = Endpoint {
            port: door.listener.local_addr()?.port(),
            token: door.token.clone(),
        };
        // Nobody reads half of it.
        let draft = door.file.with_extension("tmp");
        fs::create_dir_all(door.file.parent().expect("it is in a folder"))?;
        fs::write(&draft, serde_json::to_vec(&endpoint)?)?;
        fs::rename(draft, &door.file)?;
        Ok(door)
    }

    pub async fn next(&self) -> io::Result<TcpStream> {
        self.listener.accept().await.map(|(stream, _)| stream)
    }

    pub fn token(&self) -> Option<&str> {
        Some(&self.token)
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
    }
}

pub async fn knock(home: &Path, port: u16) -> Option<(TcpStream, Option<String>)> {
    let endpoint: Endpoint = serde_json::from_slice(&fs::read(path(home, port)).ok()?).ok()?;
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, endpoint.port)).await.ok()?;
    Some((stream, Some(endpoint.token)))
}

fn path(home: &Path, port: u16) -> PathBuf {
    home.join(FOLDER).join(format!("control-{port}.json"))
}

#[cfg(test)]
mod tests {
    use futures_util::future::join;

    use super::*;

    #[tokio::test]
    async fn the_way_in_is_in_a_file_for_as_long_as_the_door_is_there() {
        let home = tempfile::tempdir().unwrap();
        assert!(knock(home.path(), 1).await.is_none());
        let door = Door::open(home.path(), 1).await.unwrap();
        let (come, knocked) = join(door.next(), knock(home.path(), 1)).await;
        let (stream, token) = knocked.unwrap();
        assert_eq!(come.unwrap().peer_addr().unwrap(), stream.local_addr().unwrap());
        assert_eq!(token.as_deref(), door.token());
        let folder = door.file.parent().unwrap().to_owned();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "no draft is left");
        drop(door);
        assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
    }
}
