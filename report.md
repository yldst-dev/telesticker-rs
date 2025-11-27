아래는 **“Rust + TUI(터미널 UI) 기반 텔레그램 스티커 자동 업로드 툴/봇”**을 만들 때 필요한 **핵심 라이브러리(필수/권장/옵션)**와 **텔레그램 스티커 업로드에 필요한 API·제약·설계 포인트**를 한 번에 정리한 보고서입니다. (기준 문서: Telegram Bot API 9.2, 2025-08-15 표기) ([core.telegram.org][1])

---

## 1) 개발 방향(권장 아키텍처)

이 프로젝트는 “채팅으로 대화하는 봇”이라기보다, **로컬에서 실행하는 TUI 업로더**로 설계하는 게 편합니다.

* **TUI(App)**: 파일/폴더 선택, 스티커 메타(이모지/키워드) 입력, 업로드 진행률/로그 표시
* **Telegram API Client**: Bot API 호출(스티커 업로드/스티커셋 생성/추가/수정)
* **Validator/Preprocess**: 파일 형식/해상도/길이/용량 검사(+필요시 변환)
* **Local DB/Cache(선택)**: 업로드 기록(중복 방지), 실패 재시도 큐

---

## 2) 텔레그램 스티커 업로드에 “진짜로” 필요한 Bot API 지식

### 2.1 핵심 메서드(스티커셋 관리)

* `createNewStickerSet`: 봇이 **새 스티커 세트 생성**

  * **name 규칙**: 문자/숫자/밑줄만, **반드시 `_by_<bot_username>`로 끝나야 함**
  * 초기 **stickers는 1~50개** 필요
  * `sticker_type`로 regular/mask/custom_emoji 지정 ([core.telegram.org][2])
* `addStickerToSet`: 봇이 만든 세트에 스티커 추가 (성공 시 True)

  * “이모지 스티커셋(= custom emoji)”은 최대 200, 일반은 **최대 120** 안내 ([docs.rs][3])
* `uploadStickerFile`: 스티커 파일을 “나중에 쓰기 위한 file_id” 형태로 업로드

  * `.WEBP/.TGS/.WEBM` 지원으로 파라미터가 바뀐 변경이력 존재 ([core.telegram.org][4])

### 2.2 “Mixed-format sticker packs” 변화(중요)

최근 Bot API 변경으로 **createNewStickerSet에서 sticker_format 파라미터가 빠지고**, `InputSticker`에 `format` 필드가 들어가는 흐름이 명시돼 있습니다. 즉, 구현 시에는 **각 스티커마다 포맷을 함께 관리**하는 방식이 안전합니다. ([core.telegram.org][4])

### 2.3 InputSticker에 들어가는 것(업로드 방식 포함)

`InputSticker.sticker`는 일반적으로 다음 중 하나로 전달합니다.

* `file_id`(권장): 텔레그램 서버에 이미 있는 파일
* URL 문자열: 텔레그램이 URL에서 가져오게 함(단, **애니/비디오는 URL 업로드 불가**)
* `attach://<file_attach_name>`: multipart/form-data로 새 파일 업로드 ([docs.aiogram.dev][5])

teloxide에서도 `InputSticker`가 키워드/마스크 포지션 등을 포함하는 구조로 제공됩니다. ([docs.rs][6])

---

## 3) 스티커 파일 포맷/제약(자동 검사 필수)

### 3.1 정적(Static): PNG/WEBP

* 투명 배경 필요, 최대 크기/해상도 조건 존재

  * **최대 512KB**, **최대 512×512**, “한 변은 512px” 조건 ([core.telegram.org][7])

### 3.2 애니(Animated): TGS(Lottie)

* 캔버스 512×512, 3초 이내, 루프, 60fps 등 제약 ([core.telegram.org][8])
* 파일 크기 제한은 문서 표현이 갈립니다:

  * Lottie 스펙 쪽은 **Bodymovin 렌더 후 64KB** 요구를 명시 ([core.telegram.org][8])
  * import-stickers 쪽은 **Max 512KB**를 안내 ([core.telegram.org][7])
    → 구현 팁: “업로드 전 검사 기준”은 **64KB 목표 + 512KB 하드 리밋** 식으로 두 단계로 잡는 방식이 실전에서 안전합니다.

### 3.3 비디오(Video): WEBM(VP9)

* **WEBM(VP9)**, **30fps**, **최대 3초**, **최대 256KB**, **최대 512×512(한 변 512px)** ([core.telegram.org][7])
* “알파 채널(투명)” 요구가 문서에 언급(일시적 요구) ([core.telegram.org][7])

---

## 4) Rust 라이브러리 추천(필수/권장/옵션)

## A. Telegram Bot API (필수)

### 1) **teloxide**

* Rust에서 Telegram Bot API를 “프레임워크급”으로 다루는 대표 선택지
* 스티커 관련 메서드(UploadStickerFile/CreateNewStickerSet 등) 타입/메서드가 이미 노출 ([docs.rs][9])
* 레이트리밋 완화에 **Throttle adaptor** 같은 도구도 제공 ([docs.rs][10])

> 대안(옵션): `reqwest`로 Bot API를 직접 때리는 “순수 HTTP 구현”도 가능하지만, 타입 안전성과 생산성은 teloxide 쪽이 보통 유리합니다.

---

## B. TUI (필수)

### 2) **ratatui + crossterm**

* `ratatui`: 위젯/레이아웃 중심의 대표 Rust TUI 크레이트 ([docs.rs][11])
* `crossterm`: 키 입력/리사이즈/터미널 제어(크로스플랫폼) ([docs.rs][12])

### 3) 텍스트 입력 위젯

* `tui-textarea`: TUI에서 멀티라인 입력(이모지/키워드 편집 화면 만들기 좋음) ([docs.rs][13])

### 4) (선택) TUI에서 이미지 미리보기

* `ratatui-image`: 이미지를 터미널에 렌더(환경 제약이 커서 “옵션”) ([Crates][14])

---

## C. 비동기/동시성 (필수)

* `tokio`: 네트워크 + 비동기 작업 런타임(텔레그램 API 호출과 궁합 좋음) ([docs.rs][15])
* 채널/이벤트 루프: `tokio::sync::mpsc` (UI 이벤트 ↔ 업로드 워커 분리)

---

## D. 스캔/검증/변환 (권장)

* 폴더 스캔: `walkdir`
* 이미지 검사/리사이즈: `image` (+ webp 인코딩은 crate 조합 또는 외부 툴)
* 비디오/애니 검사:

  * 현실적으로 **ffprobe/ffmpeg 외부 호출**이 제일 간단합니다(조건이 빡세서 “정확한 검사”가 중요).
  * Rust 내장만 고집하면 구현 난이도가 크게 올라갑니다.

---

## E. UX/운영 편의 (권장)

* 진행률/스피너: `indicatif` ([docs.rs][16])
* 로깅: `tracing`, `tracing-subscriber`
* 에러/결과: `anyhow`, `thiserror`
* 설정 파일: `serde`, `toml`/`serde_json`
* 시크릿: `secrecy`(토큰/민감값 출력 방지)

---

## F. (선택) 로컬 DB/캐시

* 중복 업로드 방지/재시도/작업 이력: `sqlite` + (`rusqlite` 또는 `sqlx`)

---

## 5) 구현 난이도를 확 낮추는 업로드 전략 2가지

### 전략 A) **uploadStickerFile → file_id → create/add** (권장)

1. 파일을 `uploadStickerFile`로 올려 file_id 확보
2. `createNewStickerSet`에 file_id 기반 `InputSticker` 목록(1~50) 넣어서 생성
3. 나머지는 `addStickerToSet`로 순차 추가

* 장점: multipart `attach://` 조립을 거의 안 건드려도 됨
* 근거: teloxide에 upload_sticker_file 시그니처가 깔끔하게 있음 ([docs.rs][17])

### 전략 B) createNewStickerSet를 multipart `attach://`로 한 번에

* 호출 수는 줄지만, 스티커 50개 첨부/매칭/에러 처리까지 구현이 까다롭습니다.
* TUI + 안정성 목표면 A가 보통 더 빠르고 튼튼합니다.

---

## 6) TUI 화면 구성(추천)

* **왼쪽**: 작업 단계(Setup → Scan → Validate → Upload → Done)
* **가운데**: 스티커 파일 리스트(상태: 대기/검증실패/업로드중/성공/실패)
* **오른쪽**: 선택한 스티커의 메타 편집(emoji_list / keywords / mask_position)
* **하단**: 로그/에러(최근 50줄), 단축키 도움말

단축키 예:

* `j/k` 이동, `space` 선택, `e` 메타 편집, `u` 업로드 시작/재시도, `f` 필터(실패만 보기), `q` 종료

---

## 7) Cargo.toml 예시(출발점)

버전은 “latest”로 고정하기보다, 아래처럼 **주요 크레이트(특히 ratatui/crossterm/teloxide)는 호환되는 조합으로 pin** 하는 편이 안정적입니다.

* TUI: ratatui 0.29, crossterm 0.29, tui-textarea 0.7 ([docs.rs][11])
* Telegram: teloxide 0.17.x 라인 ([docs.rs][9])

---

## 8) 개발 체크리스트(안전/성공률 올리는 포인트)

* 스티커셋 생성 name 규칙: `_by_<bot_username>` 강제 검사 ([core.telegram.org][2])
* 파일 포맷별 Validator: (용량/해상도/길이/fps/코덱) 실패 시 업로드 버튼 비활성화
* “봇이 생성한 세트만 수정 가능” 케이스를 에러로 명확히 표기(사용자가 가장 많이 헷갈립니다) ([docs.rs][3])
* 대량 업로드는 레이트리밋/차단 방지 위해 Throttle/지연/재시도(backoff) ([docs.rs][10])
* Bot API 자체 또는 로컬 Bot API 서버 사용 시 업로드 한도 차이도 가이드에 표기(필요 시) ([core.telegram.org][1])

가능합니다. **일반(regular) / 마스크(mask) 스티커셋은 “최대 120개”**까지 올릴 수 있습니다. ([core.telegram.org][1])
다만 보통 “120개를 한 번에”는 안 되고, 흐름이 이렇게 나뉩니다.

* **처음 생성(`createNewStickerSet`)**: 초기 스티커는 **1~50개만** 넣을 수 있습니다. ([core.telegram.org][1])
* **추가(`addStickerToSet`)**: 이후 스티커를 계속 추가해서 **최대 120개까지** 채웁니다. ([core.telegram.org][1])
* 참고로 **커스텀 이모지 스티커셋(custom_emoji)** 은 **최대 200개**까지입니다. ([core.telegram.org][1])

만약 120개에서 더 넣으려 하면, API에서 “스티커가 너무 많다” 류 에러(예: **STICKERPACK_STICKERS_TOO_MUCH / STICKERS_TOO_MUCH**)로 막힙니다. ([core.telegram.org][2])

추가로 많이 걸리는 함정 2개만 체크해 보시면 좋습니다.

1. **봇이 만든 스티커셋만** `addStickerToSet`로 수정 가능 ([core.telegram.org][1])
2. **세트 안 스티커 포맷은 일치**해야 합니다(다른 포맷 섞이면 실패) ([core.telegram.org][3])
