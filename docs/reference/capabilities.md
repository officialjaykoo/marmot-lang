# 능력

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

부작용은 함수가 매개변수로 받은 능력 값으로만 한다(`fs: Fs`, `db: Db`, `net: Net`, `rand: Rand`, `clock: Clock`, `log: Log`, `ffi: Ffi`, `workers: Workers`). `ffi: Ffi`는 메서드가 없고 `declare function`으로 선언한 C 함수에 첫 인자로 넘긴다.

## fs.readText

```ts
fs.readText(path: string): Result<string, FsError>
```

작업 폴더 안 파일 읽기.

- TS와 다른 점: 전역 `fs` 대신 능력 매개변수.
- 예: `fs.readText("notes.txt")`

## fs.writeText

```ts
fs.writeText(path: string, text: string): Result<int, FsError>
```

파일 쓰기(폴더는 만듦). 쓴 글자 수.

- 예: `fs.writeText("out/a.txt", "hi")`

## fs.listFiles

```ts
fs.listFiles(dir: string): Result<string[], FsError>
```

아래 모든 파일의 `/` 구분 상대 경로(코드 포인트 순).

- 예: `fs.listFiles("docs")`

## db.get

```ts
db.get<T>(table: Table<T>, id: string): Option<T>
```

id로 행 하나.

- 예: `db.get(notes, "n1")`

## db.all

```ts
db.all<T>(table: Table<T>): T[]
```

모든 행(id 순).

- 예: `db.all(notes)`

## db.insert

```ts
db.insert<T>(table: Table<T>, row: T): Result<T, DbError>
```

행 넣기. 같은 id가 있으면 `DUPLICATE_ID`.

- 예: `db.insert(notes, { id: "n1", text: "hi" })`

## db.update

```ts
db.update<T>(table: Table<T>, row: T): Result<T, DbError>
```

행 바꾸기. 없으면 `NOT_FOUND`.

- 예: `db.update(notes, { id: "n1", text: "bye" })`

## db.delete

```ts
db.delete<T>(table: Table<T>, id: string): Result<T, DbError>
```

id로 행 하나 지우기. 지운 행, 없으면 `NOT_FOUND`.

- 예: `db.delete(notes, "n1")`

## db.findBy

```ts
db.findBy<T, U>(table: Table<T>, field: string, value: U): T[]
```

`field`가 `value`와 같은 행들(id 순). 필드 이름은 리터럴, 기본값 필드만, 값 타입은 검증기가 확인. SQL에는 묶은 매개변수로만 들어간다.

- 예: `db.findBy(notes, "text", "hi")`

## rand.uuid

```ts
rand.uuid(): string
```

무작위 UUID v4.

- TS와 다른 점: `crypto.randomUUID()` 대신 능력.
- 예: `rand.uuid()`

## rand.uuidV7

```ts
rand.uuidV7(clock: Clock): string
```

시각이 앞에 오는 UUID 버전 7(RFC 9562). 나중에 만든 것이 글 순서로도 뒤라, DB 행을 id 순으로 읽으면 만든 순서(같은 밀리초 안에서도 차례를 지킴).

- TS와 다른 점: `crypto.randomUUID()`(v4, 전역) 대신 능력; 시각은 받은 `clock`에서.
- 예: `rand.uuidV7(clock)`

## log.info

```ts
log.info(message: string): int
```

stderr에 한 줄 `info: message`. 문장으로 쓴다(돌려주는 0은 쓰지 않음).

- TS와 다른 점: 전역 `console.info` 대신 능력.
- 예: `log.info("started")`

## log.warn

```ts
log.warn(message: string): int
```

stderr에 한 줄 `warn: message`.

- TS와 다른 점: `console.warn` 대신.
- 예: `log.warn("slow")`

## log.error

```ts
log.error(message: string): int
```

stderr에 한 줄 `error: message`.

- TS와 다른 점: `console.error` 대신.
- 예: `log.error("failed")`

## clock.nowMs

```ts
clock.nowMs(): int
```

1970년부터의 밀리초.

- TS와 다른 점: `Date.now()` 대신 능력.
- 예: `clock.nowMs()`

## workers.start

```ts
workers.start<T, U>(f: (a0: T) => U): Worker<T, U>
```

맨 위 함수 `f(msg: In, …능력): Out`를 자기 스레드에서 메시지마다 부르는 워커 `Worker<In, Out>`. `f`가 쓰는 능력은 여기에 함께 넘긴다. 메시지·답은 데이터 타입만(값을 복사해 넘기므로).

- TS와 다른 점: `new Worker("file.js")` 대신; 공유 메모리 없음.
- 예: `workers.start(square)`

## workers.postMessage

```ts
workers.postMessage<T, U>(worker: Worker<T, U>, msg: T): int
```

`msg`를 복사해 워커에 보내고 바로 돌아온다(값 0).

- TS와 다른 점: 웹 `worker.postMessage(msg)`와 같은 뜻(구조적 복제).
- 예: `workers.postMessage(w, 7)`

## workers.receive

```ts
workers.receive<T, U>(worker: Worker<T, U>): Result<U, string>
```

아직 받지 않은 가장 오래된 메시지의 답(보낸 순서). 기다릴 메시지가 없거나 워커가 멈췄으면 `err`.

- TS와 다른 점: `onmessage` 콜백 대신 기다려 받기.
- 예: `workers.receive(w)`

## net.get

```ts
net.get(url: string): Result<NetResponse, NetError>
```

HTTP GET 하나(리다이렉트 따라감, 10초 제한). 404 등도 `ok`.

- TS와 다른 점: `fetch` 대신 능력, 동기.
- 예: `net.get("https://example.com")`
