# telesticker-rs

Rust 기반 터미널 TUI 텔레그램 스티커 업로더.

## 특징
- PNG/WEBP 자동 규격 보정(세로 512px, 가로 초과 시 중앙 크롭) 및 크기 제한 검사.
- 50개로 스티커셋 생성 후 나머지 최대 120개까지 자동 추가.
- 폴더/파일 다중 선택, 로그 패널(j/k/마우스 휠), 진행 게이지, 이모지 개별 설정.
- `.env`에 토큰/소유자 ID 저장, 없는 경우 TUI에서 입력.

## 필요 환경
- Rust 1.77+ (macOS / Linux 확인)
- 텔레그램 봇 토큰: `TELEGRAM_BOT_TOKEN`
- 스티커 소유자 ID(숫자): `TELEGRAM_OWNER_ID`
- ffprobe(비디오 검증용, 없으면 용량만 검사)

## 실행
```bash
cargo run
```
키: t 토큰 · i 소유자ID · b 베이스명 · n 제목 · d 경로입력 · o 폴더선택 · p 파일선택 · g getMe · e 이모지 · u 업로드 · l 로그토글 · q 종료, 이동 ↑/↓(파일), j/k(로그).

## macOS 유니버셜 빌드
```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
lipo -create -output target/universal/telesticker-rs \
  target/aarch64-apple-darwin/release/telesticker-rs \
  target/x86_64-apple-darwin/release/telesticker-rs
```

## GitHub Actions
`.github/workflows/macos-universal.yml`가 유니버셜 바이너리(arm64+amd64)를 빌드하고 아티팩트로 업로드합니다.
