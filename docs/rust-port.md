# Rust 이행 기록

기준 main 9c6f27446673d03fe6195f0f10e250aafffba05d. TS typecheck, build, Vitest 24파일 390건 통과. 원격 main 보호 해제 상태, v0.5.0 및 npm latest 0.5.0 확인. 후보 0.6.0.

## 실서비스 검증 계획

릴리스 실행 파일과 임시 npm 설치본에서 동일 프로필로 읽기만 수행한다. 인증과 member me의 ID, 개인 드라이브, 목록과 메타데이터의 관계, changes 첫 페이지와 마지막 revision 및 file.id를 넘긴 다음 페이지, 다운로드 바이트를 TS와 비교한다. project/post/wiki/calendar/reservation/messenger/stream/contact 목록은 배열과 항목 필드를 대조한다. mail list는 테스트 메일 계정에서만 한다. 읽음 처리, 발송 및 알림은 일반 계정에서 제외한다.
격리 공간 확인 후 생성한 고유 폴더 및 합성 파일에 한해 업로드, 같은 크기 갱신, 해시, 이동과 이름 변경, push/pull 및 dry-run, 휴지통과 정리를 확인한다. 영구 삭제, 잘못된 응답과 커서, 재시도, 리다이렉트, 경로 이탈, 인증 실패, 설정 변경 및 다른 서비스 쓰기는 모의 환경에서 검증한다. 실데이터와 인증 값은 저장하지 않는다.

## 구현 범위

- `dooray-core`는 비동기 클라이언트와 설정, 오류 종류, 서비스 규칙, Drive 미러링을 제공한다. 실제 HTTP 전송은 내부에서 처리하며 복제한 클라이언트도 연결과 요청 제한을 공유한다. `DriveOps` 구현을 교체해 미러링을 테스트할 수 있다.
- `dooray-cli`는 명령 해석, 설정 경로, 입력·확인과 표·CSV·JSON 출력 및 종료 코드 변환을 담당한다. Commander 등록 정보에서 만든 명령 정의와 도움말을 바이너리에 포함한다. 비교 기준인 TypeScript CLI는 배포 파일에 포함하지 않는다.
- IMAP/SMTP와 브라우저 연동은 Node 어댑터가 담당한다. 비밀값은 자식 프로세스의 표준 입력으로 전달한다. Drive 소비자는 기본 feature를 끄고 Rust 라이브러리만 사용한다. 연동 어댑터 실패 메시지는 민감한 원문 대신 작업 종류와 오류 상태만 표시한다.
- Drive changes는 한 페이지를 조회하며 이후 요청에서 같은 revision과 다른 파일 ID를 사용할 수 있다. 추가 필드나 큰 정수 값의 타입을 보존한다. 서버가 제공하지 않은 이어받기 규칙은 추가하지 않았다.

## 0.6.0 후보 검증 기록

| 검사 | 결과 |
|---|---|
| 최초 TypeScript 기준 | 24파일 390건, typecheck와 빌드 통과 |
| 수정 후 npm | 임시 디렉터리 npm ci, typecheck, build, 전체 409건 통과 |
| 명령 비교 | 158개 명령, 실행 기록 330건 일치, 도움말 192개 일치. TS와 Rust 각각 명령 테스트 234건 통과 |
| Rust | fmt, clippy 경고 금지, workspace 테스트 15건, release, core 최소 구성, 독립 소비자 1건 통과 |
| 배포 절차 | actionlint와 모의 게시 4건 통과. 무결성 충돌, 이미 게시된 동일 파일, 누락된 배포본, latest 검증 |
| 실조회 | TS·release·npm 임시 설치본 3종을 비교해 16개 경로 통과. 인증과 사용자 정보, Drive 목록·변경분·다음 페이지·파일·메타데이터·다운로드 해시, 프로젝트·업무·위키·캘린더·예약 자원·메신저 채널·연락처·스트림 |
| 실쓰기 | 승인한 프로젝트의 Drive에서 release와 npm 임시 설치본 각 13개 확인 통과. 같은 크기 갱신, 해시, 이름 변경·이동, dry-run, 크기 건너뛰기, 강제 push·pull 포함. 각 실행의 파일 1개와 폴더 2개를 휴지통으로 이동하고 원래 위치가 비었음을 확인. 영구 삭제 없음 |
| 미검증 | 기관 IMAP·POP3 차단으로 메일 실조회 1개 경로를 사용자 지시에 따라 필수 조건에서 제외했다. 기관 브라우저 로그인 및 메일 프로토콜은 모의 검증만 수행했다. 실제 발송·알림, 영구 삭제, 장애 유도는 하지 않았다 |
| 로컬 플랫폼 | macOS arm64와 x64(Rosetta), Linux arm64와 x64(Docker, glibc 2.36)에서 tarball 설치와 실행 통과. Windows arm64·x64는 MSVC 교차 빌드만 통과. 6개 네이티브 환경은 검증 브랜치 Actions로 별도 판정 |

`npm run test:parity`는 동일 입력의 HTTP 메서드·경로·쿼리·본문, 인증 헤더 존재, multipart 해시, stdout/stderr와 종료 상태를 비교한다. 파일·설정 변경과 모의 메일 요청은 공통 테스트에서 양쪽에 같은 단언을 적용한다. 실행마다 바뀌는 임시 경로, 기본 일정 시각, 병렬 이름 조회 순서만 정규화한다. JSON은 필드의 누락 여부와 타입을 포함해 비교한다. 아래 횟수는 명령별 비교 호출 수로, 모든 옵션 조합이나 실서비스 성공을 의미하지 않는다.

비교 과정에서 도움말과 잘못된 인자 처리, 확인 문구, 작성자가 회원이 아닌 댓글에 없던 필드가 생기는 문제를 수정했다. 위험한 기존 동작과의 차이는 의도적이다. 미러링은 파일명 충돌·경로 이탈·심볼릭 링크·불완전한 페이지가 발견되면 삭제를 진행하지 않는다. 다운로드는 같은 폴더의 임시 파일에 스트리밍한 뒤 완료 시 교체한다. `tests/mirror.rs`와 `tests/transport.rs`에서 대소문자 별칭, 링크, 목록 이상과 잘린 응답을 재현한다.

## 원격 검증 결과와 최초 등록

- 2026-12-18, 검증 브랜치 `rust-verify/0.6.0`의 [f902ca425ff0ccf43cdb28d8e14b0fbe3ed8b17e](https://github.com/hkkimlab/dooray-cli/commit/f902ca425ff0ccf43cdb28d8e14b0fbe3ed8b17e)에서 [Actions 50241930881](https://github.com/hkkimlab/dooray-cli/actions/runs/50241930881) 성공. 필수 검사와 6개 네이티브 작업 모두 성공했다. 검증 전용 실행이라 publish, registry-install은 실행되지 않았다.
- macOS arm64·x64, Windows arm64·x64, Linux arm64·x64에서 빌드한 뒤 같은 메인 tarball과 플랫폼 tarball을 임시 prefix에 설치했다. 각 환경에서 버전·도움말·JSON·인증 오류·사용법 오류·인자·바이너리 누락 안내를 확인했다. Linux 바이너리에서 가장 높은 glibc 심볼 버전은 두 대상 모두 2.34였다. 최초 로컬 glibc 불일치는 빌드 환경을 맞춰 해결했다.
- 다운로드한 7개 tarball의 메타데이터와 바이너리 형식을 검사하고 SHA-512를 로컬 `artifacts/integrity.json`에 기록했다. Actions macOS arm64 산출물의 로컬 재설치와 실조회 16개 경로도 모두 통과했다. 프로젝트 로컬 설치에서 `node_modules/.bin/dooray`를 확인했다.
- [기존 메인 0.5.0 게시](https://github.com/hkkimlab/dooray-cli/actions/runs/49241619609)에 사용한 publish.yml을 유지했다. 관리 계정으로 메인과 신규 패키지 6개의 쓰기 권한을 확인했다. 새 패키지는 [npm 최초 등록 절차](https://github.blog/changelog/2026-10-02-npm-staged-publishing-now-supports-creating-new-packages/)로 위 검증을 거친 실제 산출물을 stage에 올려 등록한 뒤 각각 hkkimlab/dooray-cli의 publish.yml에 직접 게시 권한을 설정했다. [npm은 같은 버전의 대기본이 존재하면 게시를 허용하지 않으므로](https://docs.npmjs.com/cli/v11/commands/npm-stage/) 최초 등록용 대기본만 정리한 뒤 정식 태그 실행에서 검증한 파일을 게시한다.

## 재검증과 게시

1. `npm ci`, `npm run typecheck`, `npm run build`, `npm test`, `node scripts/commands.mjs --check`, `cargo build`, `npm run test:parity` 및 publish.yml의 Rust 검사를 실행한다. 명령 추가 시 `node scripts/commands.mjs`로 정의를 갱신한다.
2. `npm run pack:rust` 후 `npm run test:install`로 임시 레지스트리에서 검증한다. 수동 실조회는 `npm run test:install -- --live <release 실행파일>`로 실행한다. 실쓰기 스크립트는 명시적으로 승인된 프로젝트 드라이브를 DOORAY_TEST_DRIVE에 지정한 경우에만 `npm run test:install -- --live-drive`로 실행한다. 정리 실패 시 임시 폴더의 비공개 recovery.json으로 직접 생성한 ID만 확인한다.
3. 일반 push와 PR은 Linux 검사만 한다. `rust-verify/**` 브랜치와 수동 검증은 게시 권한 없이 6개 플랫폼의 설치를 확인한다. 해당 SHA의 결과를 확인하고 npm 권한을 확인하기 전에는 main과 태그를 push하지 않는다.
4. 최초 점검 당시 npm latest는 0.5.0이고 플랫폼 패키지 6개는 미등록이었다. 스코프 관리자는 각 패키지의 최초 등록 권한과 [npm Trusted Publisher](https://docs.npmjs.com/trusted-publishers/)의 저장소 hkkimlab/dooray-cli, 워크플로 publish.yml, npm publish 허용을 확인해야 한다. 기존 메인 패키지 신뢰만으로 신규 패키지의 권한을 가정하지 않는다. [신규 패키지 stage](https://docs.npmjs.com/staged-publishing/)도 공개 placeholder를 만들기 때문에 사전 점검에 사용하지 않는다.
5. 모든 조건을 충족한 경우에만 검증한 main SHA에 v0.6.0을 붙인다. 태그 실행에서 검증한 tarball만 사용한다. 기존 버전의 SHA-512가 다르면 중단한다. 플랫폼 6개와 메인의 버전·무결성·latest 및 optionalDependencies를 확인하고 6개 환경에서 정확한 버전과 기본 설치를 모두 확인한다. 이후 로컬에서 `npm run test:install -- --published --live`로 실조회를 확인한다.

## 명령 대조

Commander 등록 기준. 별칭 task → post, post comment edit → update, wiki page comment edit → update. 공통 옵션은 --profile --env -o/--format --limit --quiet --no-color --debug -v/--version -h/--help. *는 필수 옵션이다.

| 명령 | 인자 | 옵션 | 상태 | 검증 및 차이 |
|---|---|---|---|---|
| `auth login` |  |  | Rust | 비교 3회 |
| `auth sso` |  | `--id <username> --token-name <name>` | Rust | 비교 13회 · 외부 연동 모의 |
| `auth status` |  |  | Rust | 비교 4회 · 실조회 |
| `auth list` |  |  | Rust | 비교 4회 |
| `auth remove` | `<profile>` |  | Rust | 비교 2회 |
| `config get` | `[key]` |  | Rust | 비교 3회 |
| `config set` | `<key> <value>` |  | Rust | 비교 6회 |
| `cache clear` |  |  | Rust | 비교 1회 |
| `doctor` |  |  | Rust | 비교 3회 |
| `drive drives` |  | `--type <type> --scope <scope>` | Rust | 비교 1회 · 실조회 |
| `drive list` | `[folder]` | `--drive <drive>` | Rust | 비교 6회 · 실조회 |
| `drive get` | `<file>` | `--drive <drive>` | Rust | 비교 3회 · 실조회 |
| `drive download` | `<file>` | `--drive <drive> -O, --output <path>` | Rust | 비교 2회 · 실조회 |
| `drive upload` | `<localPath>` | `--drive <drive> --parent <folder>` | Rust | 비교 1회 · 실쓰기 |
| `drive update` | `<file> <localPath>` | `--drive <drive>` | Rust | 비교 1회 · 실쓰기 |
| `drive mkdir` | `<name>` | `--drive <drive> --parent <folder>` | Rust | 비교 1회 · 실쓰기 |
| `drive rename` | `<file> <newName>` | `--drive <drive>` | Rust | 비교 1회 · 실쓰기 |
| `drive mv` | `<file> <destFolder>` | `--drive <drive>` | Rust | 비교 1회 · 실쓰기 |
| `drive cp` | `<file> <destFolder>` | `--drive <drive> --to-drive <drive>` | Rust | 비교 1회 |
| `drive rm` | `<file>` | `--drive <drive> --permanent -y, --yes` | Rust | 비교 4회 · 실쓰기 (휴지통만) |
| `drive link list` | `<file>` | `--drive <drive> --expired` | Rust | 비교 1회 |
| `drive link get` | `<file> <linkId>` | `--drive <drive>` | Rust | 비교 1회 |
| `drive link create` | `<file>` | `--drive <drive> --scope <scope>* --expires <date>*` | Rust | 비교 2회 |
| `drive link update` | `<file> <linkId>` | `--drive <drive> --scope <scope> --expires <date>` | Rust | 비교 1회 |
| `drive link delete` | `<file> <linkId>` | `--drive <drive> -y, --yes` | Rust | 비교 1회 |
| `drive changes` |  | `--drive <drive> --since <revision> --file-id <id> --size <n>` | Rust | 비교 6회 · 실조회 |
| `drive pull` | `<remoteFolder> <localDir>` | `--drive <drive> --delete --dry-run --force -y, --yes` | Rust | 비교 5회 · 실쓰기 |
| `drive push` | `<localDir> <remoteFolder>` | `--drive <drive> --delete --dry-run --force -y, --yes` | Rust | 비교 3회 · 실쓰기 |
| `calendar list` |  |  | Rust | 비교 1회 · 실조회 |
| `calendar get` | `<calendar>` |  | Rust | 비교 1회 |
| `calendar create` | `<name>` | `--color <hex> --subscription-url <url>` | Rust | 비교 2회 |
| `calendar delete` | `<calendar>` | `-y, --yes` | Rust | 비교 2회 |
| `calendar members` | `<calendar>` | `--member <who=role> --group <email=role> -y, --yes` | Rust | 비교 3회 |
| `calendar busy` | `<members...>` | `--from <time> --to <time>` | Rust | 비교 1회 |
| `calendar event list` |  | `--calendar <calendar> --from <time> --to <time> --post-type <type> --category <category>` | Rust | 비교 4회 |
| `calendar event get` | `<eventId>` | `--calendar <calendar>*` | Rust | 비교 1회 |
| `calendar event create` |  | `--calendar <calendar> --subject <text> --from <time> --to <time> --body <html> --location <text> --whole-day --attendee <who> --cc <who> --email-attendee <email> --alarm <minutes> --private --free --repeat <frequency> --interval <n> --until <date> --byday <days> --bymonthday <days> --bymonth <months>` | Rust | 비교 3회 |
| `calendar event update` | `<eventId>` | `--calendar <calendar> --subject <text> --from <time> --to <time> --body <html> --location <text> --whole-day --attendee <who> --cc <who> --email-attendee <email> --alarm <minutes> --private --free --repeat <frequency> --interval <n> --until <date> --byday <days> --bymonthday <days> --bymonth <months>` | Rust | 비교 1회 |
| `calendar event delete` | `<eventId>` | `--calendar <calendar>* --delete-type <type> -y, --yes` | Rust | 비교 3회 |
| `reservation resource list` |  |  | Rust | 비교 1회 · 실조회 |
| `reservation resource reservable` |  | `--category <category>` | Rust | 비교 1회 |
| `reservation resource all` |  | `--category <category>` | Rust | 비교 1회 |
| `reservation resource get` | `<resourceId>` |  | Rust | 비교 1회 |
| `reservation list` |  | `--resource <id> --from <time> --to <time>` | Rust | 비교 1회 |
| `reservation get` | `<reservationId>` |  | Rust | 비교 1회 |
| `reservation create` |  | `--resource <id>* --subject <text> --from <time> --to <time> --whole-day --class <class> --alarm <minutes> --repeat <frequency> --interval <n> --until <date> --byday <days> --bymonthday <days> --bymonth <months>` | Rust | 비교 2회 |
| `reservation update` | `<reservationId>` | `--update-type <type> --subject <text> --from <time> --to <time> --whole-day --class <class> --alarm <minutes> --repeat <frequency> --interval <n> --until <date> --byday <days> --bymonthday <days> --bymonth <months>` | Rust | 비교 2회 |
| `reservation cancel` | `<reservationId>` | `--delete-type <type> -y, --yes` | Rust | 비교 2회 |
| `member list` |  | `--search <name> --user-code <code> --email <address>` | Rust | 비교 2회 |
| `member get` | `<member>` |  | Rust | 비교 1회 · 실조회 |
| `project list` |  | `--search <text> --type <type> --scope <scope> --state <state>` | Rust | 비교 1회 · 실조회 |
| `project get` | `<project>` |  | Rust | 비교 1회 |
| `project create` |  | `--code <code>* --description <text> --scope <scope> --category <id>` | Rust | 비교 1회 |
| `project update` | `<project>` | `--code <code> --description <text> --category <id>` | Rust | 비교 2회 |
| `project archive` | `<project>` |  | Rust | 비교 1회 |
| `project activate` | `<project>` |  | Rust | 비교 1회 |
| `project categories` |  |  | Rust | 비교 1회 |
| `project is-creatable` | `<code>` |  | Rust | 비교 2회 |
| `project milestone list` |  | `--project <project>*` | Rust | 비교 1회 |
| `project milestone get` | `<id>` | `--project <project>*` | Rust | 비교 1회 |
| `project milestone create` |  | `--project <project>* --name <name>* --started-at <date> --ended-at <date>` | Rust | 비교 1회 |
| `project milestone update` | `<id>` | `--project <project>* --name <name> --status <status> --started-at <date> --ended-at <date>` | Rust | 비교 1회 |
| `project milestone delete` | `<id>` | `--project <project>* -y, --yes` | Rust | 비교 1회 |
| `project workflow list` |  | `--project <project>*` | Rust | 비교 1회 |
| `project workflow create` |  | `--project <project>* --name <name>* --class <class>* --order <n>` | Rust | 비교 2회 |
| `project workflow update` | `<workflow>` | `--project <project>* --name <name> --class <class> --order <n>` | Rust | 비교 1회 |
| `project workflow delete` | `<workflow>` | `--project <project>* --move-to <workflow>* -y, --yes` | Rust | 비교 1회 |
| `project tag list` |  | `--project <project>*` | Rust | 비교 1회 |
| `project tag get` | `<tag>` | `--project <project>*` | Rust | 비교 2회 |
| `project tag create` |  | `--project <project>* --name <name>* --color <hex>` | Rust | 비교 1회 |
| `project tag group` | `<group>` | `--project <project>* --mandatory --no-mandatory --select-one --no-select-one` | Rust | 비교 2회 |
| `project member list` |  | `--project <project>*` | Rust | 비교 1회 |
| `project member get` | `<member>` | `--project <project>*` | Rust | 비교 1회 |
| `project member add` | `<member>` | `--project <project>* --role <role>` | Rust | 비교 2회 |
| `project member remove` | `<member>` | `--project <project>* -y, --yes` | Rust | 비교 1회 |
| `project member-group list` |  | `--project <project>*` | Rust | 비교 1회 |
| `project member-group get` | `<group>` | `--project <project>*` | Rust | 비교 1회 |
| `project template list` |  | `--project <project>*` | Rust | 비교 1회 |
| `project template get` | `<template>` | `--project <project>* --no-interpolation` | Rust | 비교 1회 |
| `project template create` |  | `--project <project>* --body-json <json> --name <name> --subject <text> --body <markdown>` | Rust | 비교 3회 |
| `project template update` | `<template>` | `--project <project>* --body-json <json> --name <name> --subject <text> --body <markdown>` | Rust | 비교 1회 |
| `project template delete` | `<template>` | `--project <project>* -y, --yes` | Rust | 비교 1회 |
| `project hook create` |  | `--project <project>* --url <url>* --type <type> --event <event> --include-body` | Rust | 비교 2회 |
| `project wiki-hook create` |  | `--project <project>* --url <url>* --event <event> --message-type <type> --disabled` | Rust | 비교 1회 |
| `project email create` |  | `--project <project>* --email <address>* --name <name>` | Rust | 비교 1회 |
| `project email get` | `<id>` | `--project <project>*` | Rust | 비교 1회 |
| `post list` | `[project]` | `--project <project> --status <classes> --workflow <workflow> --milestone <milestone> --tag <tag> --to <who> --assignee <who> --from <who> --cc <who> --unassigned --parent <post> --number <n> --subject <text> --created <range> --updated <range> --due <range> --order <order>` | Rust | 비교 4회 · 실조회 |
| `post search` | `<projectOrKeyword> [keyword]` | `--project <project>` | Rust | 비교 1회 |
| `post get` | `<post>` | `--project <project>` | Rust | 비교 4회 |
| `post create` | `[project]` | `--subject <text> --title <text> --body <text> --body-file <path> --html --to <who> --cc <who> --to-group <group> --cc-group <group> --due <date> --milestone <milestone> --tag <tag> --priority <priority> --mention <who> --link-task <post> --dry-run --project <project> --parent <post> --template <template> --workflow <workflow> --draft` | Rust | 비교 5회 |
| `post update` | `<post>` | `--subject <text> --title <text> --body <text> --body-file <path> --html --to <who> --cc <who> --to-group <group> --cc-group <group> --due <date> --milestone <milestone> --tag <tag> --priority <priority> --mention <who> --link-task <post> --dry-run --project <project> --parent <post> --editor` | Rust | 비교 3회 |
| `post replace` | `<post>` | `--project <project> --old <text> --old-file <path> --new <text> --new-file <path> --all --dry-run` | Rust | 비교 3회 |
| `post done` | `<post>` | `--project <project>` | Rust | 비교 1회 |
| `post reopen` | `<post>` | `--project <project>` | Rust | 비교 1회 |
| `post workflow` | `<post> <workflow>` | `--project <project> --member <who>` | Rust | 비교 1회 |
| `post move` | `<post>` | `--project <project> --to-project <project>* --no-sub-posts` | Rust | 비교 1회 |
| `post parent` | `<post> <parentPost>` | `--project <project>` | Rust | 비교 1회 |
| `post comment list` | `<post>` | `--project <project> --desc --since <time> --author <name>` | Rust | 비교 3회 |
| `post comment latest` | `<post>` | `--project <project> -n, --count <n>` | Rust | 비교 1회 |
| `post comment get` | `<post> <commentId>` | `--project <project>` | Rust | 비교 1회 |
| `post comment add` | `<post>` | `--project <project> --body <text> --body-file <path> --html --file <path>` | Rust | 비교 2회 |
| `post comment update` | `<post> <commentId>` | `--project <project> --body <text> --body-file <path> --html` | Rust | 비교 1회 |
| `post comment delete` | `<post> <commentId>` | `--project <project> -y, --yes` | Rust | 비교 2회 |
| `post file list` | `<post>` | `--project <project>` | Rust | 비교 1회 |
| `post file upload` | `<post> <localPath>` | `--project <project>` | Rust | 비교 1회 |
| `post file download` | `<post> <fileId>` | `--project <project> -O, --output <path>` | Rust | 비교 1회 |
| `post file download-all` | `<post>` | `--project <project> -O, --output <dir>` | Rust | 비교 1회 |
| `post file delete` | `<post> <fileId>` | `--project <project> -y, --yes` | Rust | 비교 1회 |
| `wiki list` |  | `--search <text>` | Rust | 비교 1회 · 실조회 |
| `wiki tree` | `<wiki>` | `--depth <n>` | Rust | 비교 1회 |
| `wiki file upload` | `<wiki> <localPath>` |  | Rust | 비교 1회 |
| `wiki file download` | `<wiki> <attachFileId>` | `-O, --output <path>` | Rust | 비교 1회 |
| `wiki page list` |  | `--wiki <wiki>* --parent <page>` | Rust | 비교 1회 |
| `wiki page get` | `<page>` | `--wiki <wiki>` | Rust | 비교 4회 |
| `wiki page create` |  | `--wiki <wiki>* --subject <text> --title <text> --body <markdown> --body-file <path> --parent <page> --referrer <who> --file <path> --attach <attachFileId>` | Rust | 비교 1회 |
| `wiki page update` | `<page>` | `--wiki <wiki> --subject <text> --title <text> --body <markdown> --body-file <path> --editor` | Rust | 비교 2회 |
| `wiki page replace` | `<page>` | `--wiki <wiki> --old <text> --old-file <path> --new <text> --new-file <path> --all --dry-run` | Rust | 비교 2회 |
| `wiki page move` | `<page>` | `--wiki <wiki> --parent <page> --to-wiki <wiki> --before <page> --first --no-children` | Rust | 비교 3회 |
| `wiki page delete` | `<page>` | `--wiki <wiki> -y, --yes` | Rust | 비교 2회 |
| `wiki page referrers` | `<page>` | `--wiki <wiki> --set <who> -y, --yes` | Rust | 비교 2회 |
| `wiki page links` | `<page>` | `--wiki <wiki> --expired` | Rust | 비교 1회 |
| `wiki page comment list` | `<page>` | `--wiki <wiki>` | Rust | 비교 1회 |
| `wiki page comment get` | `<page> <commentId>` | `--wiki <wiki>` | Rust | 비교 1회 |
| `wiki page comment add` | `<page>` | `--wiki <wiki> --body <markdown> --body-file <path>` | Rust | 비교 1회 |
| `wiki page comment update` | `<page> <commentId>` | `--wiki <wiki> --body <markdown> --body-file <path>` | Rust | 비교 1회 |
| `wiki page comment delete` | `<page> <commentId>` | `--wiki <wiki> -y, --yes` | Rust | 비교 1회 |
| `wiki page file list` | `<page>` | `--wiki <wiki>` | Rust | 비교 1회 |
| `wiki page file upload` | `<page> <localPath>` | `--wiki <wiki> --type <type>` | Rust | 비교 1회 |
| `wiki page file download` | `<page> <fileId>` | `--wiki <wiki> -O, --output <path>` | Rust | 비교 1회 |
| `wiki page file download-all` | `<page>` | `--wiki <wiki> -O, --output <dir>` | Rust | 비교 1회 |
| `wiki page file delete` | `<page> <fileId>` | `--wiki <wiki> -y, --yes` | Rust | 비교 1회 |
| `messenger send` | `[text]` | `--to <who> --channel <channel> --hook <name> --bot-name <name> --stdin` | Rust | 비교 7회 |
| `messenger channel list` |  | `--type <type> --search <text> --all --name-budget <seconds>` | Rust | 비교 15회 · 실조회 |
| `messenger channel create` |  | `--title <title>* --type <type> --member <who> --capacity <n>` | Rust | 비교 1회 |
| `messenger channel join` | `<channel>` | `--member <who>` | Rust | 비교 1회 |
| `messenger channel leave` | `<channel>` | `--member <who> -y, --yes` | Rust | 비교 2회 |
| `messenger logs` | `<channel>` | `-n, --count <n> --all --since <time> --until <time> --count-only` | Rust | 비교 21회 |
| `messenger upload` | `<channel> <localPath>` |  | Rust | 비교 1회 |
| `messenger download` | `<channel> <fileId>` | `-O, --output <path>` | Rust | 비교 2회 |
| `messenger thread` | `<channel> [text]` | `--log <logId> --thread-text <text> --stdin` | Rust | 비교 2회 |
| `messenger reply` | `<channel> <logId> [text]` | `--stdin` | Rust | 비교 1회 |
| `messenger edit` | `<channel> <logId> [text]` | `--stdin` | Rust | 비교 1회 |
| `messenger delete` | `<channel> <logId>` | `-y, --yes` | Rust | 비교 2회 |
| `mail login` |  | `--username <email> --imap-host <host> --imap-port <port> --smtp-host <host> --smtp-port <port> --no-verify` | Rust | 비교 1회 · 외부 연동 모의 |
| `mail logout` |  | `-y, --yes` | Rust | 비교 2회 · 외부 연동 모의 |
| `mail list` |  | `--unread --search <text> --size <n> --folder <folder>` | Rust | 비교 3회 · 외부 연동 모의 |
| `mail get` | `<mail>` | `--folder <folder>` | Rust | 비교 3회 · 외부 연동 모의 |
| `mail send` |  | `--to <address> --cc <address> --bcc <address> --subject <text> --body <text> --body-file <path> --html --attach <path>` | Rust | 비교 3회 · 외부 연동 모의 |
| `mail reply` | `<mail>` | `--folder <folder> --body <text> --body-file <path> --html --cc <address> --all -y, --yes` | Rust | 비교 2회 · 외부 연동 모의 |
| `stream list` |  | `--size <n> --unread --before <cursor> --all` | Rust | 비교 3회 · 실조회 |
| `contact list` |  |  | Rust | 비교 1회 · 실조회 |
| `contact get` | `<id>` |  | Rust | 비교 1회 |
| `contact search` | `<keywords...>` |  | Rust | 비교 1회 |
| `incoming-hook create` |  | `--name <name>* --service <type> --project <project>` | Rust | 비교 2회 |
| `incoming-hook get` | `<id>` |  | Rust | 비교 1회 |
| `incoming-hook delete` | `<id>` | `-y, --yes` | Rust | 비교 2회 |
| `completion` | `<shell>` |  | Rust | 비교 4회 |
| `__complete` | `[words...]` |  | Rust | 비교 5회 |
