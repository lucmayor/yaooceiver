use chrono::TimeDelta;
use clap::Parser;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::File;
use std::io::{self, BufReader, Error, prelude::*};
use std::net::{TcpListener, TcpStream};
use std::num::ParseIntError;
use std::str::FromStr;
use std::thread;
use std::time::Duration;
use thiserror::Error;

#[derive(Serialize, Deserialize, Debug)]
struct Entry {
    r#type: Type,
    info: String,
    timestamp: i64,
    tags: Vec<String>,
}

impl ToString for Entry {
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

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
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
    #[error("Regex error")]
    RegexError,
    #[error("SQLX error")]
    SQLXError,
    #[error("Structurization error")]
    Structures,
    #[error("Generic unknown error")]
    Unknown,
}
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    #[arg(short, long, default_value = "6769")]
    port: i64,
}

fn main() -> Result<(), ReceiverError> {
    let args: Args = Args::parse();

    let db = futures::executor::block_on(async {
        sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(3)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename("database.sqlite")
                    .create_if_missing(true),
            )
            .await
            .expect("ERROR: Could not open database connection")
    });

    let addr = "127.0.0.1:".to_owned() + &args.port.to_string();
    let listener = TcpListener::bind(addr)?;

    loop {
        for stream in listener.incoming() {
            if let Ok(mut st) = stream {
                let _ = st.set_write_timeout(Some(Duration::new(5, 0)));
                let _ = st.set_read_timeout(Some(Duration::new(5, 0)));

                let mut read_buf = String::new();
                st.read_to_string(&mut read_buf)?;
                let response: Entry = serde_json::from_str(&read_buf)?;

                let entry_type: &Type = &response.r#type;

                let received_time = chrono::Local::now().timestamp();
                match entry_type {
                    Type::Comment => {
                        let _exec = match futures::executor::block_on(async {
                            sqlx::query!(
                                "INSERT INTO comments (comment, publish_time, received_time) VALUES (?, ?, ?)",
                                response.info,
                                response.timestamp,
                                received_time
                            ).execute(&db).await
                        }) {
                            Ok(_) => {
                                println!("SUCCESS: Saved {} to database.", response.info);
                            }
                            Err(e) => {
                                println!("FAILED: Could not save {} to database.", response.info);
                            }
                        };
                    }
                    Type::Task => {
                        if let Ok(entry_split) = parse_time(response.info.clone()) {
                            let _exec = match futures::executor::block_on(async {
                                sqlx::query!(
                                    "INSERT INTO tasks (comment, timestamp, publish_time, received_time) VALUES (?, ?, ?, ?)",
                                    entry_split.0,
                                    entry_split.1,
                                    response.timestamp,
                                    received_time
                                ).execute(&db).await
                            }) {
                                Ok(_) => {
                                    println!("SUCCESS: Saved {} to database.", entry_split.0);
                                }
                                Err(e) => {
                                    println!(
                                        "FAILED: Could not save {} to database.",
                                        entry_split.0
                                    );
                                }
                            };
                        } else {
                            // not splittable -- no "todo by" time
                            let _exec = match futures::executor::block_on(async {
                                sqlx::query!(
                                "INSERT INTO tasks (comment, publish_time, received_time) VALUES (?, ?, ?)",
                                response.info,
                                response.timestamp,
                                received_time
                            ).execute(&db).await
                            }) {
                                Ok(suc) => {
                                    println!("SUCCESS: Saved {} to database.", response.info);
                                }
                                Err(e) => {
                                    println!(
                                        "FAILED: Could not save {} to database.",
                                        response.info
                                    );
                                }
                            };
                        }
                    }
                    Type::Reminder => {
                        if let Ok(entry_split) = parse_time(response.info.clone()) {
                            let _exec = match futures::executor::block_on(async {
                                sqlx::query!(
                                    "INSERT INTO reminders (comment, timestamp, publish_time, received_time) VALUES (?, ?, ?, ?)",
                                    entry_split.0,
                                    entry_split.1,
                                    response.timestamp,
                                    received_time
                                ).execute(&db).await
                            }) {
                                Ok(_) => {
                                    println!("SUCCESS: Saved {} to database.", entry_split.0);
                                }
                                Err(e) => {
                                    println!(
                                        "FAILED: Could not save {} to database.",
                                        entry_split.0
                                    );
                                }
                            };
                        } else {
                            println!("FAILED: Could not save {} to database.", response.info);
                        }
                    }
                }
            } else {
                // do i need this?
                println!("FAILED (Connection): New connection detected, could not connect.");
            }
        }
    }
}

fn parse_time(comment: String) -> Result<(String, i64), ReceiverError> {
    let reg = Regex::new(r"^(<entry>.*)\s(?:by|in)\s(<time>.*)$").unwrap();
    let res: Result<(String, i64), ReceiverError> = match reg.captures(&comment) {
        Some(res) => {
            let entry_str = &res["entry"];
            let humantime_str = &res["time"];

            let duration = humantime_str
                .parse::<humantime::Duration>()
                .expect(&format!(
                    "HUMANTIME ERROR: Could not parse time from string {}",
                    humantime_str
                ))
                .as_secs();

            let timestamp = (chrono::Local::now()
                + TimeDelta::try_seconds(duration.try_into().unwrap()).unwrap())
            .timestamp();

            Ok((entry_str.to_owned(), timestamp))
        }
        None => Err(ReceiverError::RegexError),
    };

    res
}
