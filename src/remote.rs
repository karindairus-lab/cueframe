use serde::Deserialize;
use std::{io::{Read,Write},net::{Ipv4Addr,TcpListener,TcpStream,UdpSocket},sync::{Arc,Mutex,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender}},thread,time::Duration};
#[derive(Debug,Deserialize)]
#[serde(tag="action",rename_all="lowercase")]
pub enum Action{Go,Back,Release,Blackout,Master{value:f32},Scene{id:u32}}
pub struct Remote{pub address:String,pub link:String,pub actions:Receiver<Action>,state:Arc<Mutex<Vec<u8>>>,running:Arc<AtomicBool>}
impl Remote{
    pub fn start()->Result<Self,String>{
        let mut random=[0;16];getrandom::fill(&mut random).map_err(|e|e.to_string())?;let token:String=random.iter().map(|b|format!("{b:02x}")).collect();
        let listener=TcpListener::bind((Ipv4Addr::UNSPECIFIED,0)).map_err(|e|e.to_string())?;listener.set_nonblocking(true).map_err(|e|e.to_string())?;let port=listener.local_addr().map_err(|e|e.to_string())?.port();
        let ip=UdpSocket::bind((Ipv4Addr::UNSPECIFIED,0)).and_then(|socket|{socket.connect(("192.0.2.1",9))?;Ok(socket.local_addr()?.ip())}).unwrap_or(Ipv4Addr::LOCALHOST.into());
        let addr=format!("http://{ip}:{port}");let running=Arc::new(AtomicBool::new(true));let state=Arc::new(Mutex::new(b"{}".to_vec()));let (tx,rx)=mpsc::sync_channel(64);
        let alive=running.clone();let data=state.clone();let link=format!("{addr}/#{token}");
        thread::spawn(move||{while alive.load(Ordering::Relaxed){match listener.accept(){Ok((mut conn,_))=>{let _=conn.set_read_timeout(Some(Duration::from_millis(400)));let _=conn.set_write_timeout(Some(Duration::from_millis(400)));let _=serve(&mut conn,&token,&data,&tx);}
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(30)),Err(_)=>break}}});
        Ok(Self{address:addr,link,actions:rx,state,running})
    }
    pub fn publish(&self,data:Vec<u8>){if let Ok(mut state)=self.state.lock(){*state=data}}
}
impl Drop for Remote{fn drop(&mut self){self.running.store(false,Ordering::Relaxed)}}
fn respond(stream:&mut TcpStream,status:&str,mime:&str,body:&[u8])->std::io::Result<()>{
    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",body.len())?;stream.write_all(body)
}
fn serve(stream:&mut TcpStream,token:&str,state:&Mutex<Vec<u8>>,tx:&SyncSender<Action>)->std::io::Result<()>{
    let mut buf=Vec::with_capacity(2048);let mut part=[0;1024];let end=loop{let n=stream.read(&mut part)?;if n==0{return Ok(())}buf.extend_from_slice(&part[..n]);if buf.len()>8192{return respond(stream,"413 Content Too Large","text/plain",b"Too large")}if let Some(i)=buf.windows(4).position(|s|s==b"\r\n\r\n"){break i+4}};
    let head=String::from_utf8_lossy(&buf[..end]);let mut lines=head.lines();let mut route=lines.next().unwrap_or("").split_whitespace();let method=route.next().unwrap_or("").to_owned();let path=route.next().unwrap_or("").to_owned();
    if method=="GET"&&path=="/"{return respond(stream,"200 OK","text/html; charset=utf-8",include_bytes!("remote.html"))}
    let mut authenticated=false;let mut size=0;
    for line in lines{if let Some((key,value))=line.split_once(':'){if key.eq_ignore_ascii_case("authorization"){if let Some(key)=value.trim().strip_prefix("Bearer "){authenticated=key.len()==token.len()&&key.bytes().zip(token.bytes()).fold(0u8,|a,(b,c)|a|(b^c))==0;}}if key.eq_ignore_ascii_case("content-length"){size=value.trim().parse::<usize>().unwrap_or(usize::MAX)}}}
    if !authenticated{return respond(stream,"401 Unauthorized","text/plain",b"Open the link from the desk.")}
    if method=="GET"&&path=="/state"{let data=state.lock().map(|s|s.clone()).unwrap_or_default();return respond(stream,"200 OK","application/json",&data)}
    if method!="POST"||path!="/action"{return respond(stream,"404 Not Found","text/plain",b"Unknown route")}
    if size>256{return respond(stream,"413 Content Too Large","text/plain",b"Too large")}
    while buf.len()<end+size{let n=stream.read(&mut part)?;if n==0{return Ok(())}buf.extend_from_slice(&part[..n]);}
    let Ok(action)=serde_json::from_slice::<Action>(&buf[end..end+size])else{return respond(stream,"400 Bad Request","text/plain",b"Invalid command")};
    if matches!(action,Action::Master{value} if !(0.0..=1.).contains(&value)){return respond(stream,"400 Bad Request","text/plain",b"Invalid master")}
    if tx.try_send(action).is_err(){return respond(stream,"503 Busy","text/plain",b"Desk is busy")}
    respond(stream,"200 OK","application/json",b"{}")
}

