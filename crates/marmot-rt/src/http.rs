use super::*;

// ---------- HTTP server (`export function handle(req: HttpRequest, …): HttpResponse`) ----------

/// The value of `--name value` / `--name=value` on the command line.
pub(crate) fn flag(name: &str) -> Option<String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        if let Some(rest) = argv[i].strip_prefix("--") {
            match rest.split_once('=') {
                Some((k, v)) if k == name => return Some(v.to_string()),
                Some(_) => {}
                None if rest == name => return argv.get(i + 1).cloned(),
                None => i += 1,
            }
        }
        i += 1;
    }
    None
}

/// Sends `body` with exactly `headers` (`Content-Length` is added by `tiny_http`).
pub(crate) fn respond(rq: tiny_http::Request, status: i64, headers: Vec<tiny_http::Header>, body: String) {
    let len = body.len();
    let res = tiny_http::Response::new(
        tiny_http::StatusCode(status as u16),
        headers,
        std::io::Cursor::new(body.into_bytes()),
        Some(len),
        None,
    );
    let _ = rq.respond(res);
}

/// A JSON error body for a response the server makes itself (bad request, crash).
pub(crate) fn respond_error(rq: tiny_http::Request, status: i64, message: &str) {
    let ct = tiny_http::Header::from_bytes(&b"content-type"[..], &b"application/json"[..]).expect("static header");
    respond(rq, status, vec![ct], serde_json::json!({ "error": message }).to_string());
}

/// An `HttpResponse` record (fields in name order: body, headers, status). Consumes `body`.
pub(crate) fn http_response(status: i64, content_type: Option<&str>, body: V) -> V {
    let headers = marmot_map_new(1, 1);
    if let Some(ct) = content_type {
        map_insert(headers, new_str("content-type".into()), new_str(ct.into()));
    }
    record(&[("body", body, true), ("headers", headers, true), ("status", status, false)])
}

/// `http.json(status, value)`: the value as JSON text, `content-type: application/json`.
#[no_mangle]
pub extern "C" fn marmot_http_json(status: i64, value: V) -> V {
    let mut text = String::new();
    stringify(value, &mut text);
    http_response(status, Some("application/json"), new_str(text))
}

/// `http.text(status, text)`: `content-type: text/plain; charset=utf-8`.
#[no_mangle]
pub extern "C" fn marmot_http_text(status: i64, text: V) -> V {
    marmot_dup(text);
    http_response(status, Some("text/plain; charset=utf-8"), text)
}

/// `http.empty(status)`: no body, no headers (`204 No Content`).
#[no_mangle]
pub extern "C" fn marmot_http_empty(status: i64) -> V {
    http_response(status, None, new_str(String::new()))
}

/// The `tiny_http` form of an `HttpResponse`, or why it cannot be sent.
pub(crate) fn response_parts(res: V) -> Result<(i64, Vec<tiny_http::Header>, String), String> {
    let status = field(res, 2);
    if !(100..=599).contains(&status) {
        return Err(format!("handle returned status {status} (must be 100..599)"));
    }
    let mut headers = Vec::new();
    let m = map(field(res, 1));
    for (k, v) in m.keys.iter().zip(&m.vals) {
        // A name is a token and a value has no line break (no header injection).
        let name_ok =
            !s(*k).is_empty() && s(*k).bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
        if !name_ok || s(*v).contains(['\r', '\n']) {
            return Err(format!("handle returned a bad header {:?}", s(*k)));
        }
        let h = tiny_http::Header::from_bytes(s(*k).as_bytes(), s(*v).as_bytes())
            .map_err(|_| format!("handle returned a bad header {:?}", s(*k)))?;
        headers.push(h);
    }
    Ok((status, headers, s(field(res, 0)).to_string()))
}

/// A request as plain Rust data, for the worker thread that runs `handle`.
pub(crate) struct Job {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) query: Vec<(String, String)>,
    pub(crate) headers: std::collections::BTreeMap<String, String>,
    pub(crate) body: String,
}

/// What the worker answers: the response, or the crash message.
pub(crate) type Reply = Result<Result<(i64, Vec<tiny_http::Header>, String), String>, String>;

thread_local! {
    /// Set on the server's worker thread while `handle` runs: where a crash is reported.
    pub(crate) static CRASH: std::cell::RefCell<Option<std::sync::mpsc::Sender<Reply>>> = const { std::cell::RefCell::new(None) };
}

/// On the server's worker thread inside `handle`: reports the crash to the server and stops
/// this thread for good (compiled code has no unwinding, so the thread cannot go on; its
/// values stay allocated). Elsewhere returns and the program stops as usual.
pub(crate) fn handler_crashed(msg: &str) {
    // a crashed request or message changes nothing in the database
    let _ = unit_release(false, false);
    if let Some(tx) = CRASH.with(|c| c.borrow_mut().take()) {
        let _ = tx.send(Err(msg.to_string()));
        end_thread();
    }
    if let Some(tx) = WORKER_CRASH.with(|c| c.borrow_mut().take()) {
        let _ = tx.send(Err(msg.to_string()));
        end_thread();
    }
}

/// Ends this (crashed) thread without going back through its frames. On Windows the thread
/// exits (`ExitThread`: its stack and OS thread are given back; the values its frames held stay
/// allocated, a few per crash). A parked thread instead would keep a whole thread per crash, so
/// requests that crash on purpose could pile up threads until the server cannot start one.
/// Elsewhere a forced exit (`pthread_exit`) unwinds, which compiled frames do not support:
/// the thread parks for good.
pub(crate) fn end_thread() -> ! {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn ExitThread(code: u32) -> !;
        }
        // SAFETY: nothing on this thread runs again. The frames skipped (compiled code, the
        // request loop, the thread's start) own only heap values and channel ends, which leak;
        // no other thread points into this stack. Thread-local destructors run as the thread
        // exits.
        unsafe { ExitThread(0) }
    }
    #[cfg(not(windows))]
    loop {
        std::thread::park();
    }
}

/// A Rust panic inside the runtime while compiled code runs on a server or worker thread is a
/// crash of that request or worker (the thread cannot unwind through compiled code).
pub(crate) fn install_crash_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let msg = info
                .payload()
                .downcast_ref::<&str>()
                .map(|m| m.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "runtime panic".into());
            handler_crashed(&msg);
            default_hook(info);
        }));
    });
}

/// A thread that runs `handle` for each job it receives, one at a time.
pub(crate) fn spawn_worker(
    handle: extern "C" fn(V) -> V,
) -> std::sync::mpsc::Sender<(Job, std::sync::mpsc::Sender<Reply>)> {
    let (tx, rx) = std::sync::mpsc::channel::<(Job, std::sync::mpsc::Sender<Reply>)>();
    let spawned = std::thread::Builder::new().name("marmot-handle".into()).stack_size(THREAD_STACK).spawn(move || {
        stack_guarantee();
        frames::mark_stack_top();
        for (job, reply) in rx {
            CRASH.with(|c| *c.borrow_mut() = Some(reply.clone()));
            let before = here_live();
            let what = format!("{} {}", job.method, job.path);
            let query = marmot_map_new(1, 1);
            for (k, v) in job.query {
                map_insert(query, new_str(k), new_str(v));
            }
            let headers = marmot_map_new(1, 1);
            for (k, v) in job.headers {
                map_insert(headers, new_str(k), new_str(v));
            }
            let req = record(&[
                ("body", new_str(job.body), true),
                ("headers", headers, true),
                ("method", new_str(job.method), true),
                ("path", new_str(job.path), true),
                ("query", query, true),
            ]);
            unit_begin();
            let res = handle(req);
            // an exception that left `handle`: 500, and nothing changes in the database
            let thrown = take_uncaught();
            let parts = match &thrown {
                Some(t) => {
                    eprint!("marmot: uncaught exception: {t}\n{}", frames::thrown_trace());
                    Err(format!("uncaught exception: {t}"))
                }
                None => {
                    let p = response_parts(res);
                    marmot_drop(res);
                    p
                }
            };
            leak_check(before, &what);
            let parts = match thrown {
                Some(_) => {
                    let _ = unit_release(false, false);
                    parts
                }
                None => match unit_end() {
                    Ok(()) => parts,
                    Err(m) => Err(m),
                },
            };
            CRASH.with(|c| *c.borrow_mut() = None);
            let _ = reply.send(Ok(parts));
        }
    });
    if let Err(e) = spawned {
        panic_msg(&format!("cannot start the request thread: {e}"));
    }
    tx
}

/// Serves HTTP on `--port` (default 8080, 0 = any free port) of `--host` (default 127.0.0.1),
/// several requests at once (`--threads n`, default the CPU count within 2..16), each request
/// thread taking one at a time: each becomes an `HttpRequest` record for `handler` (the compiled
/// `handle`, which consumes it), whose `HttpResponse` is sent as it is. `handle` runs on a
/// worker thread: when it crashes (overflow, division by zero, …) the request gets 500, the
/// message goes to stderr, and a new worker takes the next request. Prints
/// `listening on http://host:port` first. Returns only when the server cannot start (code 2).
#[no_mangle]
pub extern "C" fn marmot_serve(handler: i64) -> i64 {
    let host = flag("host").unwrap_or_else(|| "127.0.0.1".into());
    let port = flag("port").unwrap_or_else(|| "8080".into());
    let server = match tiny_http::Server::http(format!("{host}:{port}")) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("marmot: cannot listen on {host}:{port}: {e}");
            return 2;
        }
    };
    let bound = server.server_addr().to_ip().map_or(port, |a| a.port().to_string());
    println!("listening on http://{host}:{bound}");
    let _ = std::io::stdout().flush();
    // SAFETY: `handler` is the address of the compiled `fn(HttpRequest) -> HttpResponse` wrapper.
    let handle: extern "C" fn(V) -> V = unsafe { std::mem::transmute::<i64, extern "C" fn(V) -> V>(handler) };
    install_crash_hook();
    // Several requests at once: each request thread has its own `handle` thread (own heap).
    let threads = flag("threads")
        .and_then(|t| t.parse::<usize>().ok())
        .filter(|n| (1..=256).contains(n))
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 16));
    let server = std::sync::Arc::new(server);
    for _ in 1..threads {
        let s = server.clone();
        let spawned =
            std::thread::Builder::new().name("marmot-request".into()).spawn(move || take_requests(&s, handle));
        if let Err(e) = spawned {
            panic_msg(&format!("cannot start a request thread: {e}"));
        }
    }
    take_requests(&server, handle);
    0
}

/// Takes requests from `server` one at a time and answers each with `handle` (run on this
/// thread's own `handle` thread, which is replaced when it crashes).
pub(crate) fn take_requests(server: &tiny_http::Server, handle: extern "C" fn(V) -> V) {
    let mut worker = spawn_worker(handle);
    for mut rq in server.incoming_requests() {
        let mut body = String::new();
        if std::io::Read::read_to_string(rq.as_reader(), &mut body).is_err() {
            respond_error(rq, 400, "body is not UTF-8");
            continue;
        }
        let url = rq.url().to_string();
        let (path, q) = url.split_once('?').unwrap_or((&url, ""));
        // Header names in lower case; a repeated header joined with ", ".
        let mut headers = std::collections::BTreeMap::<String, String>::new();
        for h in rq.headers() {
            let k = h.field.as_str().as_str().to_ascii_lowercase();
            let v = h.value.as_str();
            headers.entry(k).and_modify(|x| *x = format!("{x}, {v}")).or_insert_with(|| v.to_string());
        }
        let job = Job {
            method: rq.method().as_str().to_string(),
            path: path.to_string(),
            query: form_urlencoded::parse(q.as_bytes()).map(|(k, v)| (k.into_owned(), v.into_owned())).collect(),
            headers,
            body,
        };
        let what = format!("{} {}", job.method, job.path);
        let (tx, rx) = std::sync::mpsc::channel();
        let reply = match worker.send((job, tx)) {
            Ok(()) => rx.recv().unwrap_or_else(|_| Err("the request thread stopped".into())),
            Err(_) => Err("the request thread stopped".into()),
        };
        match reply {
            Ok(Ok((status, headers, body))) => respond(rq, status, headers, body),
            Ok(Err(m)) => {
                eprintln!("marmot: {m}");
                respond_error(rq, 500, "internal error");
            }
            Err(m) => {
                eprintln!("marmot: {what} crashed: {m}");
                respond_error(rq, 500, "internal error");
                worker = spawn_worker(handle);
            }
        }
    }
}

/// `http.match(req, method, pattern)`: the `:name` segments of `pattern` (percent-decoded) as a
/// record `{ name: string, … }` when the method and every other segment match, else `none`.
/// Borrows its arguments.
#[no_mangle]
pub extern "C" fn marmot_http_match(req: V, method: V, pattern: V) -> V {
    // HttpRequest = { body, headers, method, path, query } in field order.
    if s(field(req, 2)) != s(method) {
        return none_h();
    }
    let got: Vec<&str> = s(field(req, 3)).split('/').collect();
    let want: Vec<&str> = s(pattern).split('/').collect();
    if got.len() != want.len() {
        return none_h();
    }
    let mut params: Vec<(&str, String)> = Vec::new();
    for (w, g) in want.iter().zip(&got) {
        if let Some(name) = w.strip_prefix(':') {
            match percent_encoding::percent_decode_str(g).decode_utf8() {
                Ok(v) if !g.is_empty() => params.push((name, v.into_owned())),
                _ => return none_h(),
            }
        } else if w != g {
            return none_h();
        }
    }
    params.sort_by(|a, b| a.0.cmp(b.0));
    let fields: Vec<(&str, V, bool)> = params.into_iter().map(|(n, v)| (n, new_str(v), true)).collect();
    some(record(&fields), true)
}
