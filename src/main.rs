use chrono::TimeDelta;
use clap::Parser;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::io::{self, prelude::*};
use std::net::{TcpListener, TcpStream};
use std::num::ParseIntError;
use std::str::FromStr;
use std::string::FromUtf8Error;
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
    #[error("Conversion error")]
    FromUTF8(#[from] FromUtf8Error),
    #[error("Regex error")]
    RegexError,
    #[error("SQLX error")]
    SQLXError,
    #[error("Structurization error")]
    Structures,
    #[error("Generic error")]
    Unknown,
}

impl ReceiverError {
    fn to_status(&self) -> i32 {
        match &self {
            ReceiverError::ParseInt(_) => 500,
            ReceiverError::IO(_) => 500,
            ReceiverError::Serde(_) => 400,
            ReceiverError::RegexError => 400,
            ReceiverError::SQLXError => 502,
            ReceiverError::Structures => 500,
            ReceiverError::Unknown => 418,
            ReceiverError::FromUTF8(_) => 500,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct ServerResponse {
    status: i32,
}

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    #[arg(short, long, default_value = "6769")]
    port: i64,
}

fn main() -> Result<(), ReceiverError> {
    println!("INITIALIZING DB CONNECTION.");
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

    println!("STARTING LISTENER.");

    let addr = "127.0.0.1:".to_owned() + &args.port.to_string();
    let listener = TcpListener::bind(addr)?;

    loop {
        for stream in listener.incoming() {
            if let Ok(mut st) = stream {
                dbg!(&st);
                let _ = st.set_write_timeout(Some(Duration::new(5, 0)));
                let _ = st.set_read_timeout(Some(Duration::new(5, 0)));

                let mut len_buf = [0u8; 4];
                st.read_exact(&mut len_buf)?;
                let in_len = u32::from_be_bytes(len_buf);

                let mut buffer = vec![0u8; in_len.try_into().unwrap()];
                st.read_exact(&mut buffer)?;
                let read_buf = String::from_utf8(buffer)?;
                dbg!(&read_buf);

                let response: Entry = serde_json::from_str(&read_buf)?;

                let entry_type: &Type = &response.r#type;

                let received_time = chrono::Local::now().timestamp();
                let mut input_id: Option<i64> = None;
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
                            Ok(sql_res) => {
                                println!("SUCCESS (COMMENT): Saved {} to database.", response.info);
                                input_id = Some(sql_res.last_insert_rowid());
                                let _ = serv_response(Ok(()), &st);
                            }
                            Err(e) => {
                                println!(
                                    "FAILED (COMMENT): Could not save {} to database. ({})",
                                    response.info,
                                    e.to_string()
                                );
                                let _ = serv_response(Err(ReceiverError::SQLXError), &st);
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
                                Ok(sql_res) => {
                                    println!(
                                        "SUCCESS (TASK;TIMED): Saved {} to database.",
                                        entry_split.0
                                    );
                                    input_id = Some(sql_res.last_insert_rowid());
                                    let _ = serv_response(Ok(()), &st);
                                }
                                Err(e) => {
                                    println!(
                                        "FAILED (TASK;TIMED): Could not save {} to database. ({})",
                                        entry_split.0,
                                        e.to_string()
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
                                Ok(sql_res) => {
                                    println!(
                                        "SUCCESS (TASK;UNTIMED): Saved {} to database.",
                                        response.info
                                    );
                                    input_id = Some(sql_res.last_insert_rowid());
                                    let _ = serv_response(Ok(()), &st);
                                }
                                Err(e) => {
                                    println!(
                                        "FAILED (TASK;UNTIMED): Could not save {} to database. ({})",
                                        response.info,
                                        e.to_string()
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
                                Ok(sql_res) => {
                                    println!(
                                        "SUCCESS (REMINDER): Saved {} to database.",
                                        entry_split.0
                                    );
                                    input_id = Some(sql_res.last_insert_rowid());
                                    let _ = serv_response(Ok(()), &st);
                                }
                                Err(e) => {
                                    println!(
                                        "FAILED (REMINDER): Could not save {} to database. ({})",
                                        entry_split.0,
                                        e.to_string()
                                    );
                                }
                            };
                        } else {
                            println!(
                                "FAILED (REMINDER): Could not save {} to database due to time parsing.",
                                response.info
                            );
                        }
                    }
                }

                if let Some(row_id) = input_id {
                    for tag in response.tags {
                        let _exec = match futures::executor::block_on(async {
                            let type_str: String = response.r#type.to_string();
                            sqlx::query!(
                                "INSERT INTO tags (id, folder, tag) VALUES (?, ?, ?)",
                                row_id,
                                type_str,
                                tag
                            )
                            .execute(&db)
                            .await
                        }) {
                            Ok(_) => {
                                println!(
                                    "SUCCESS (TAG): Saved tag {} to DB for {}.",
                                    tag, response.info
                                );
                            }
                            Err(e) => {
                                println!(
                                    "FAILED (COMMENT): Could not save tag {} for {} to database. ({})",
                                    tag,
                                    response.info,
                                    e.to_string()
                                );
                            }
                        };
                    }
                }
            } else {
                // do i need this?
                println!("FAILED (CONN): New connection detected, could not connect.");
            }
        }
    }
}

fn parse_time(comment: String) -> Result<(String, i64), ReceiverError> {
    // dbg!(&comment);
    let reg = Regex::new(r"^(.*)\s(?:by|in)\s(.*)$").unwrap();
    let res: Result<(String, i64), ReceiverError> = match reg.captures(&comment) {
        Some(res) => {
            // dbg!(&res);
            let entry_str = &res[1];
            let humantime_str = &res[2];

            let timestamp: i64 = match humantime_str {
                "15" => (chrono::offset::Local::now() + Duration::from_secs(900)).timestamp(),
                "30" => (chrono::offset::Local::now() + Duration::from_secs(1800)).timestamp(),
                "45" => (chrono::offset::Local::now() + Duration::from_secs(2700)).timestamp(),
                others => {
                    let duration = others
                        .parse::<humantime::Duration>()
                        .expect(&format!(
                            "ERROR (HUMANTIME): Could not parse time from string '{}'.",
                            humantime_str
                        ))
                        .as_secs();

                    (chrono::Local::now()
                        + TimeDelta::try_seconds(duration.try_into().unwrap()).unwrap())
                    .timestamp()
                }
            };

            Ok((entry_str.to_owned(), timestamp))
        }
        None => {
            println!("ERROR? (REGEX): Couldn't parse from result!");
            Err(ReceiverError::RegexError)
        }
    };

    res
}

fn serv_response(
    res: Result<(), ReceiverError>,
    mut tcp: &TcpStream,
) -> Result<(), std::io::Error> {
    let program_status = match res {
        Ok(_) => 200,
        Err(e) => e.to_status(),
    };

    let response = serde_json::to_string(&ServerResponse {
        status: program_status,
    })
    .unwrap();
    let response_data = response.as_bytes();
    let response_size = (response_data.len() as u32).to_be_bytes();

    let _sizeout = tcp.write_all(&response_size);
    let _dataout = tcp.write_all(&response_data);

    dbg!(&_sizeout, &_dataout);

    tcp.flush()
}
