# dooray

공공 Dooray(gov-dooray)를 기본으로 하는 Dooray 명령줄 도구입니다. 드라이브 동기화, 프로젝트·업무, 위키,
캘린더, 자원 예약, 메신저, 메일(IMAP/SMTP), 연락처, 활동 스트림까지 Dooray 공식 API가 제공하는 기능을 다룹니다.

```
dooray <명사> <동사> [인자] [옵션]
```

---

## 설치

Node.js 22 이상에서 아래 명령으로 최신 정식 버전을 설치합니다.

```bash
npm install -g @hkkimlab/dooray-cli
dooray --version
dooray --help
```

### 0.6.0 Rust 이행

기존 `dooray` 명령, `task` 별칭, 프로필, YAML 경로와 인증 방식을 유지합니다. 업그레이드 후 `dooray auth status`로 선택된 프로필을 확인하세요. 기존 설정을 다시 저장할 필요가 없습니다.

npm은 현재 OS와 Node 아키텍처에 맞는 동일 버전의 실행 파일을 선택합니다. 대상은 macOS, Windows MSVC, Linux glibc 2.35 이상에서 각각 arm64와 x64입니다. Alpine/musl은 지원하지 않습니다. 설치 시 Rust 컴파일이나 별도 바이너리 다운로드는 없습니다. 선택 의존성을 생략하면 실행 파일도 빠지므로 `npm install -g --include=optional @hkkimlab/dooray-cli`로 복구하세요.

명령 처리와 출력은 Rust에서 수행합니다. IMAP/SMTP 및 기관 브라우저 로그인은 npm에 포함된 Node 어댑터를 사용합니다. `auth sso`에는 Playwright와 Chrome 또는 Chromium이 필요합니다. 설치된 Google Chrome이 없으면 `npx playwright install chromium`으로 준비하세요. 기관 인증서 문제로 TLS 검사를 해제해야 하는 경우에만 `DOORAY_SSO_INSECURE_TLS=true`를 설정하세요.

### 소스 빌드와 격리 설치 시험

최신 안정 Rust와 Node.js 22.12 이상을 준비합니다. 메인 tarball과 플랫폼 tarball을 함께 검증하려면 다음과 같이 실행합니다.

```bash
npm ci
cargo build --workspace --release --locked
npm run pack:rust
npm run test:install
```

`npm run test:install`은 임시 prefix에서 설치와 실행을 확인하고 정리합니다. 일반 검증은 실제 두레이 계정을 사용하지 않습니다. 호환성 표, 실서비스 확인 범위, 미검증 항목과 배포 절차는 [이행 기록](https://github.com/hkkimlab/dooray-cli/blob/main/docs/rust-port.md)에 있습니다.

### 다른 Rust 프로그램에서 Drive 사용

저장소를 원하는 버전으로 체크아웃하고 Cargo.toml에 경로를 지정합니다. crates.io 등록이나 npm 설치는 필요하지 않습니다.

```toml
[dependencies]
dooray-core = { path = "../dooray-cli/crates/dooray-core", default-features = false }
```

```rust
use dooray_core::{Changes, Client, Config, Result, drive::DriveOps};
use std::path::Path;

async fn fetch(token: &str, drive: &str, dest: &Path) -> Result<()> {
    let client = Client::new(Config::preset(token, "gov")?)?;
    let page = client.changes(drive, Changes {
        size: Some(20),
        ..Default::default()
    }).await?;
    if let Some(file) = page.iter().map(|row| &row["file"])
        .find(|file| file["type"] == "file")
        && let Some(id) = file["id"].as_str()
    {
        client.drive(drive).fetch(id, dest).await?;
    }
    Ok(())
}
```

`Config::new(token, base_url, file_url)`로 호스트를 주입할 수 있습니다. 같은 클라이언트와 복제본은 연결 풀과 요청 제한을 공유합니다. `changes`는 한 페이지만 반환하며 다음 요청의 `since`와 `file_id`는 호출자가 결정합니다. 추가 JSON 필드를 보존하며 큰 정수는 문자열로 전달합니다. 실행 가능한 예제는 `examples/drive-consumer`에 있습니다. 공통 코드 변경을 반영하려면 CLI와 각 소비자 앱에서 라이브러리 버전 또는 체크아웃을 갱신하고 각각 다시 빌드해야 합니다.

---

## 설정

설정 파일은 `~/.config/dooray/config.yaml`(`$XDG_CONFIG_HOME` 반영)입니다. 파일은 권한 600, 폴더는 700으로 저장하며 토큰은 로그·오류·`--debug` 출력에 찍지 않습니다.

```yaml
default_profile: gov
profiles:
  gov:
    token: "..."                       # dooray auth login 으로 저장
    env: gov                           # gov | commercial, 비워 두면 gov
    base_url: ""                       # 지정하면 프리셋 대신 사용 (중계 서버 등)
    file_url: ""
    domain: "<도메인>"                 # https://<도메인>.gov-dooray.com, auth sso 가 처음 물어보고 저장
    drive:
      default_drive_id: "<드라이브 ID>"   # 드라이브 ID 또는 프로젝트 ID
    mail:                              # dooray mail login 으로 저장
      username: <이메일>
      password: "..."
      imap_host: imap.dooray.com       # 기본값 (생략 가능)
      imap_port: 993
      smtp_host: smtp.dooray.com
      smtp_port: 465
hooks:                                 # messenger send --hook <이름>
  alerts: "https://hook.dooray.com/services/..."
```

| env | API | 파일 서버 |
|---|---|---|
| `gov` (기본) | `https://api.gov-dooray.com` | `https://file-api.gov-dooray.com` |
| `commercial` | `https://api.dooray.com` | `https://file-api.dooray.com` |

- 프로필은 `--profile <이름>` 또는 `DOORAY_PROFILE`로 고릅니다. `--env`는 호스트 프리셋만 바꿉니다.
- 값은 파일을 직접 고치거나 `dooray config get/set <키>`로 바꿉니다(`-`를 주면 표준 입력에서 읽음).
- 조회 결과 캐시(프로젝트·태그·워크플로·위키 목록 등)는 `~/.cache/dooray/<프로필>/`에 있고, `dooray cache clear`로 지웁니다.

---

## 공통 옵션과 종료 코드

| 옵션 | 설명 |
|---|---|
| `--profile <이름>` | 설정 프로필 |
| `--env gov\|commercial` | 호스트 프리셋 덮어쓰기 |
| `-o, --format table\|json\|csv` | 출력 형식 (기본 table) |
| `--limit <n>` | 목록 최대 행 수 |
| `--quiet` | 진행 메시지(stderr) 숨김 |
| `--debug` | 요청·응답 줄 출력 (토큰 제외) |
| `-v, --version` | 버전 |

종료 코드: `0` 정상 · `1` 일반 오류 · `2` 사용법 오류(이름 후보가 여럿, 확인 필요 등) · `3` 인증·권한 · `4` 없음 · `5` API·네트워크

- 지우는 명령은 확인을 묻습니다. `-y, --yes`로 건너뛰며, 터미널이 아니면(파이프·cron) `--yes` 없이는 종료 코드 2로 멈춥니다.
- 요청 속도는 Dooray 응답 헤더(`x-ratelimit-*`)에 맞춘 토큰 버킷으로 조절합니다.
- 429는 모든 요청을, 5xx·네트워크 오류는 GET·PUT·DELETE만 최대 3회 다시 보냅니다.
- 날짜에 시간대가 없으면 한국 시간(KST)으로 봅니다. `--to 2026-10-20`처럼 날짜만 주면 그날 끝까지 포함합니다.

### 이름으로 지정하기

| 대상 | 받는 값 |
|---|---|
| 프로젝트 | ID, 코드(`개발팀`) |
| 업무 | 업무 URL, 업무 ID, `프로젝트/번호`(`개발팀/12`), 번호 + `--project` |
| 멤버 | ID, `me`, 이름, 이메일 |
| 태그 / 단계 / 워크플로 / 템플릿 / 멤버 그룹 | ID 또는 이름 (태그는 `그룹:이름`도) |
| 드라이브 | 드라이브 ID, 프로젝트 ID, 드라이브 이름 (`--drive`) |
| 드라이브 파일 | ID 또는 `/폴더/파일` 경로 |
| 위키 | 위키 ID, 프로젝트 ID, 위키 이름 (`--wiki`) |
| 위키 페이지 | 페이지 URL, ID, `/상위/하위` 제목 경로(`--wiki` 필요) |
| 캘린더 / 메신저 대화방 / 자원 분류 | ID 또는 이름(제목) |
| 메일 | UID, Dooray 메일 ID, 메일 URL |

이름이 여러 개와 맞으면 후보를 보여 주고 멈춥니다(종료 코드 2). 업무·위키·메일 URL은 `*.dooray.com`과 `*.gov-dooray.com` 모두 알아듣습니다.

---

## 명령

### auth · config · cache · doctor · completion

| 명령 | 설명 |
|---|---|
| `auth login` | 토큰 저장(숨김 입력 또는 파이프) |
| `auth sso [--id] [--token-name]` | 기관 SSO로 로그인해 토큰 발급·저장 (Dooray 도메인은 처음 실행할 때 묻고 저장) |
| `auth status` | `members/me`로 토큰 확인 |
| `auth list` / `auth remove <프로필>` | 프로필 목록 / 삭제 |
| `config get [키]` / `config set <키> <값>` | 설정 읽기(비밀 값 가림)·쓰기 |
| `cache clear` | 프로필 캐시 삭제 |
| `doctor` | 설정·파일 권한·프로필·API 연결 점검 |
| `completion bash\|zsh\|fish` | 셸 자동완성 스크립트 |

### drive

| 명령 | 설명 |
|---|---|
| `drive drives [--type] [--scope]` | 드라이브 목록 |
| `drive list [폴더]` | 폴더 목록 (기본: 루트) |
| `drive get <파일>` | 메타데이터 |
| `drive download <파일> [-O 경로]` | 내려받기 |
| `drive changes [--since 리비전]` | 변경 내역 (v2) |
| `drive link list <파일>` | 공유 링크 목록 |
| `drive pull <원격폴더> <로컬폴더> [--delete --dry-run --force --yes]` | 원격 → 로컬 동기화 |
| `drive upload <로컬> [--parent]` / `drive update <파일> <로컬>` | 올리기 / 새 버전 올리기 |
| `drive mkdir` · `rename` · `mv` · `cp` · `rm [--permanent]` | 폴더·이름·이동·복사·휴지통(영구 삭제) |
| `drive link create\|get\|update\|delete` | 공유 링크 관리 |
| `drive push <로컬폴더> <원격폴더> [--delete --dry-run --force]` | 로컬 → 원격 동기화 (하위 폴더 포함, `--delete`는 휴지통으로) |

### calendar · reservation

| 명령 | 설명 |
|---|---|
| `calendar list` / `calendar get <캘린더>` / `calendar members <캘린더>` | 캘린더 목록·조회·공유 멤버 |
| `calendar busy <멤버…> [--from --to]` | 바쁜 시간 |
| `calendar event list [--calendar --from --to --post-type --category]` | 일정 목록 (50일 넘으면 나눠 조회) |
| `calendar event get <ID> --calendar` | 일정 조회 |
| `calendar create` · `delete` · `members --member/--group` | 캘린더 만들기·지우기·공유 설정 |
| `calendar event create\|update\|delete` | 일정 만들기·고치기·지우기 (반복·알림·참석자) |
| `reservation resource list` | 자원 분류 목록 |
| `reservation resource reservable [--category]` | 예약 가능한 자원 |
| `reservation resource all` / `resource get <ID>` | 모든 자원 / 자원 조회 — 예약 관리자 권한 필요 |
| `reservation list [--resource --from --to]` / `reservation get <ID>` | 예약 목록·조회 |
| `reservation create` · `update` · `cancel` | 예약하기·고치기·취소 |

### member · project

| 명령 | 설명 |
|---|---|
| `member list --search\|--user-code\|--email` / `member get <멤버>` | 멤버 검색·조회 |
| `project list [--search --type --state]` / `project get` / `project categories` | 프로젝트 목록·조회·분류 |
| `project is-creatable <코드>` | 프로젝트 이름 사용 가능 여부 |
| `project workflow list` · `milestone list` · `tag list` · `template list\|get` | 프로젝트 하위 목록 |
| `project member list\|get` · `member-group list\|get` | 프로젝트 멤버·그룹 |
| `project create` · `update` · `archive` · `activate` | 프로젝트 만들기·고치기·보관·복원 |
| `project milestone create\|update\|delete` · `workflow create\|update\|delete` | 단계·워크플로 관리 |
| `project tag create` · `tag group` · `member add\|remove` | 태그·태그 그룹·멤버 관리 |
| `project template create\|update\|delete` | 업무 템플릿 관리 |
| `project hook create` · `wiki-hook create` · `email create\|get` | 웹훅·위키 웹훅·이메일 주소 |

### post (= task)

| 명령 | 설명 |
|---|---|
| `post list [프로젝트] [--to me --from --cc --tag --status --workflow --milestone --unassigned --parent --created --updated --due --order]` | 업무 목록 |
| `post search <프로젝트> <검색어>` | 제목 검색 |
| `post get <업무>` | 업무 조회 |
| `post comment list\|latest\|get <업무>` · `post file list <업무>` | 댓글·첨부 조회 |
| `post create [프로젝트]` | 만들기 (담당자·그룹·마감·태그·템플릿·임시저장 `--draft`·멘션·업무 링크·`--dry-run`) |
| `post update <업무>` | 고치기 (안 준 값은 유지, `--editor`) |
| `post replace <업무> --old --new [--all --dry-run]` | 본문 일부만 바꾸기 |
| `post done` · `reopen` · `workflow [--member]` · `move` · `parent` | 상태·이동·상위 업무 |
| `post comment add [--file]` · `update` · `delete` | 댓글 쓰기(첨부)·고치기·지우기 |
| `post file upload\|download\|download-all\|delete` | 첨부 관리 |

### wiki

| 명령 | 설명 |
|---|---|
| `wiki list` / `wiki tree <위키> [--depth]` | 위키 목록 / 페이지 트리 |
| `wiki page list --wiki [--parent]` / `wiki page get <페이지>` | 페이지 목록·조회 |
| `wiki page referrers` · `links` · `comment list\|get` · `file list\|download` | 참조자·공유 링크·댓글·첨부 조회 |
| `wiki file download <위키> <첨부ID>` | 위키 첨부 내려받기 |
| `wiki page create` · `update` (제목·본문, 참조자 보존) | 페이지 만들기·고치기 |
| `wiki page replace` · `move` · `delete` | 본문 일부 바꾸기·이동·삭제 |
| `wiki page referrers --set` · `comment add\|update\|delete` · `file upload\|delete` · `wiki file upload` | 쓰기 명령 |

### messenger · mail · 기타

| 명령 | 설명 |
|---|---|
| `messenger channel list [--type --search --all --name-budget <초>]` | 대화방 목록. 제목 없는 방(1:1·여러 명 방)은 TITLE 칸에 나를 뺀 참여자 이름을 `, `로 이어 보입니다. json은 방마다 `participants`(`organizationMemberId`·`name`, 나 포함)와 `meId`를 더합니다. 이름은 정해 둔 시간(기본 30초) 안에서만 새로 찾습니다(아래 "회원 이름 채우기") |
| `messenger logs <대화방> [-n]` | 최신 메시지 n개 읽기 (기본 20, 비공개 API). 서버가 보낸 사람 이름을 안 주면 채웁니다 |
| `messenger logs <대화방> -n <1000 초과>` · `--all` | 1000개씩 거슬러 이어 받기 / 처음 메시지까지 |
| `messenger logs <대화방> --since --until [-n]` | 보낸 시각 범위 (KST, 양 끝 포함, CLI가 거름) |
| `messenger logs <대화방> --count-only [--all \| --since --until]` | 개수만: 단독은 최신 seq(상한), 범위·`--all`은 정확한 개수와 type별 개수 |
| `messenger send [텍스트] --to\|--channel\|--hook [--stdin]` | 보내기 (1:1·대화방·웹훅) |
| `messenger upload <대화방> <파일>` | 파일 보내기 (비공개 API) |
| `messenger download <대화방> <fileId> [-O 경로]` | 받은/보낸 파일 내려받기 (`fileId`는 `messenger logs`의 FILE 열, 비공개 API) |
| `messenger thread` · `reply` · `edit` · `delete` | 스레드·답장·고치기·지우기 |
| `messenger channel create\|join\|leave` | 대화방 만들기·참여·나가기 |
| `mail login` / `mail logout` | 메일 계정 저장·삭제 |
| `mail list\|get` · `mail send` · `mail reply [--all]` | 메일 읽기·보내기·답장 |
| `stream list [--unread --all]` | 활동 피드 (최근 2주) |
| `contact list\|get\|search` | 연락처 |
| `incoming-hook create\|get\|delete` | 수신 웹훅(봇) 관리 |

---

## drive pull/push 규칙

- 크기가 같으면 받지(올리지) 않습니다. `--force`는 항상 전송합니다.
- 원격 폴더 구조를 그대로 받습니다. 특정 폴더 이름에 대한 규칙은 없습니다.
- `pull --delete`는 원격에 없는 로컬 파일과 빈 폴더를 지웁니다. 실행 전에 확인을 묻습니다(`--yes`로 건너뜀, cron에서는 `--yes` 필요).
- `push`는 하위 폴더까지 올리고 `.`으로 시작하는 파일·폴더(`.DS_Store`, `.git` 등)는 건너뜁니다.
  `--delete`는 원격에만 있는 항목을 휴지통으로 옮기며 확인을 묻습니다.

## messenger logs 규칙

- 공개 문서에 없는 `GET /messenger/v1/channels/{id}/logs`를 씁니다. 한 번에 최대 1000개, 최신 메시지부터 옵니다.
  더 오래된 메시지는 `logId`(받은 것 중 가장 오래된 메시지)로 이어 받고, 응답의 `hasMore`가 `false`가 되면 멈춥니다.
  같은 id는 한 번만 남기고, 출력은 오래된 메시지부터입니다.
- 서버는 날짜 조건을 받지 않습니다. `--since`/`--until`은 받은 메시지를 CLI가 `sentAt`으로 거릅니다.
  `--since`보다 오래된 메시지가 나오면 그만 받지만, `--until`보다 최신인 메시지는 받은 뒤 버리므로 `--until`만 주면 처음 메시지까지 받습니다.
  날짜만 준 `--until`은 그날 23:59:59.999까지 포함합니다. 범위를 주면 기본은 범위 전체, `-n`을 함께 주면 범위 안의 최신 n개입니다.
- `seq`는 방의 첫 메시지가 1이고 하나씩 늘지만 지운 메시지 등으로 비는 번호가 있습니다. `--count-only` 단독 결과(최신 seq)는 개수의 상한일 뿐입니다.
- 여러 번 요청하면 받은 개수와 가장 오래된 날짜를 stderr에 보여 줍니다(`--quiet`로 숨김). 스레드 안 답글은 따로 받지 않습니다.

## 회원 이름 채우기

- `messenger channel list`의 참여자 이름과 `messenger logs`의 보낸 사람 이름은 회원마다 `GET /common/v1/members/{id}`로 찾습니다.
  한 번에 8개까지 동시에 묻고, 찾은 이름은 찾는 대로 회원마다 하루 동안 캐시에 둡니다(`cache clear`로 지움). 중간에 끊겨도 이미 찾은 이름은 남습니다.
- 두레이는 1초에 5번쯤만 답하므로 `messenger channel list`는 새 이름을 정해 둔 시간 안에서만 찾습니다(`--name-budget <초>`, 기본 30초).
  - 제목 없는 방의 참여자를 먼저 찾고, 그다음 제목 있는 방의 참여자를 찾습니다.
  - 캐시에 있는 이름은 시간과 상관없이 언제나 싣습니다.
  - 시간이 다 되면 새로 묻지 않고 묻던 것도 그만둔 뒤(다시 묻기 위해 기다리던 것 포함) 남은 사람의 이름은 빈 글자(`""`)로 둡니다. stderr에 이름 없는 사람 수를 알립니다(`--quiet`로 숨김). 다음 실행은 캐시에 남은 데서 이어 찾습니다.
  - `--name-budget 0`이면 새로 묻지 않고 캐시에 있는 이름만 싣습니다.
- 못 찾은 회원은 이름이 빈 글자(`""`)입니다. id를 이름 자리에 넣지 않습니다. 실패는 캐시에 두지 않아 다음 실행에서 다시 묻습니다.
- `messenger logs` 표의 SENDER 칸은 이름이 없으면 회원 id를 보입니다(json의 `name`은 빈 글자).

## 라이선스

MIT (`LICENSE`). 일부 코드는 jon890/dooray-cli(MIT)를 참고했습니다(`THIRD_PARTY_NOTICES.md`).
