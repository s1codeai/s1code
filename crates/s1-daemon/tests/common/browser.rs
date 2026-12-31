use s1_client_core::net::DaemonClient;
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_protocol::EventFrame;
use s1_transport::Connection;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

pub async fn connect(engine: Arc<Engine>) -> (DaemonClient, mpsc::UnboundedReceiver<EventFrame>) {
    let (client, daemon) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(engine, Connection::new(daemon)));
    let (client, events) = DaemonClient::over(Connection::new(client));
    assert!(
        client
            .hello("browser")
            .await
            .unwrap()
            .capabilities
            .agent_browser
    );
    (client, events)
}

pub async fn fixture() -> String {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut data = [0; 4096];
                if socket.read(&mut data).await.is_ok_and(|n| n > 0) {
                    let html = r#"<!doctype html><meta charset="utf-8"><title>Panel fixture</title><style>body{margin:0}button{width:200px;height:100px}input{display:block;width:200px;height:80px}</style>
<button onclick="this.textContent='Done'; document.body.style.background='navy'">Click me</button><input aria-label="Name" oninput="document.querySelector('button').textContent=this.value"><a href="/next">Next</a><input id="password" type="password" aria-label="Private" value="password1234">
<button id="disabled" disabled>No</button><button class="duplicate">Save</button><button class="duplicate">Save</button>
<div style="position:relative;width:200px"><button id="covered" onclick="this.textContent='Wrong'">Covered</button><div style="position:absolute;inset:0"></div></div>
<button id="later" onclick="requestAnimationFrame(()=>requestAnimationFrame(()=>this.textContent='Ready'))">Start</button>
<select aria-label="Size"><option>Small</option><option value="l">Large</option></select>
<div id="shadow"></div><a target="_blank" rel="opener" id="new-page" href="/new-tab">Open another page</a>
<button id="rename" onclick="document.title='Renamed'">Rename</button>
<div style="height:1250px"></div><button id="bottom">Below viewport</button>
<script>
  if (location.pathname === "/dynamic") {
    document.body.insertAdjacentHTML("afterbegin", '<button id="replaced" onclick="document.title=\'Wrong\'">Continue</button><select id="tier"><option>Basic</option><optgroup disabled label="Locked"><option>Premium</option></optgroup><option hidden>Internal</option><option>Public</option></select>');
    const control = document.getElementById("replaced");
    control.addEventListener("mouseenter", () => control.replaceWith(control.cloneNode(true)));
  }
  if (location.pathname === "/store") {
    document.cookie = "sid=ok; Max-Age=3600; SameSite=Strict";
    localStorage.setItem("user","remembered");
  }
  if (location.pathname === "/store" || location.pathname === "/recall") {
    document.title = (localStorage.getItem("user") || "empty") + (document.cookie.includes("sid=ok") ? " cookie" : "");
  }
  if (location.pathname === "/new-tab" && window.opener) {
    const signal = window.opener.document.createElement("button");
    signal.id = "popup-loaded";
    signal.textContent = "Popup loaded";
    window.opener.document.body.prepend(signal);
  }
  console.log('ready')
  document.querySelector('#shadow').attachShadow({mode:'open'}).innerHTML='<button id="inner" onclick="this.textContent=1">Shadow</button>';
</script>"#;
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n{html}",
                        html.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                }
            });
        }
    });
    format!("http://{address}/")
}
