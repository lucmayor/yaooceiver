use clap::Parser;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use std::fs::File;
use std::io::{self, BufReader, Error, prelude::*};
use std::net::{TcpListener, TcpStream};
use std::num::ParseIntError;
use std::str::FromStr;

#[derive(Serialize, Deserialize, Debug)]
struct Request {
    r#type: Type,
    info: String,
    timestamp: i64,
    tags: Vec<String>,
}

impl ToString for Request {
    fn to_string(&self) -> String {
        let mut output_str = String::new();

        output_str.push_str(&self.r#type.to_string());
        output_str.push(';');
        output_str.push_str(&self.info.to_owned());
        output_str.push(';');
        output_str.push_str(&self.timestamp.to_string());
        output_str.push(';');
        for i in &self.tags {
            output_str.push_str(&i);
            output_str.push(',');
        }

        output_str
    }
}

#[derive(Serialize, Deserialize, Debug)]
enum Type {
    Comment,
    Task,
    Reminder,
}

impl ToString for Type {
    fn to_string(&self) -> String {
        match self {
            Type::Comment => "c".to_owned(),
            Type::Task => "t".to_owned(),
            Type::Reminder => "r".to_owned(),
        }
    }
}

impl FromStr for Type {
    type Err = crate::ReceiverError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "t" => Ok(Type::Task),
            "r" => Ok(Type::Reminder),
            "c" => Ok(Type::Comment),
            _ => Err(ReceiverError::Structures),
        }
    }
}

#[derive(Error, Debug)]
enum ReceiverError {
    #[error("Parse Int Error")]
    ParseInt(#[from] ParseIntError),
    #[error("IO error")]
    IO(#[from] io::Error),
    #[error("Serde error")]
    Serde(#[from] serde_json::Error),
    #[error("Structurization error")]
    Structures,
    #[error("Generic unknown error")]
    Unknown,
}
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    #[arg(short, long, default_value="6769")]
    port: i64
}

fn main() -> Result<(), ReceiverError> {
    let args: Args = Args::parse();

    let addr = "127.0.0.1:".to_owned() + &args.port.to_string();
    let listener = TcpListener::bind(addr)?;
    for stream in listener.incoming() {
        match stream {
            Ok(st) => {
                
            },
            Err(e) => {

            },
        }
    }

    Ok(())
}
