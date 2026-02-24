# ragdexamfetch

A small Rust command‑line tool that monitors the examination notices on
[`https://www.ragd.org.cn/kstz`](https://www.ragd.org.cn/kstz) and pushes any
new announcements to a configured DingTalk robot. The original implementation
was a Python script; this repository now contains the Rust rewrite, which is
faster and easier to distribute as a standalone binary.

![screenshot](screenshot.jpg)

## Setup

1. **Rust toolchain**

   Install [Rust](https://rustup.rs/) and make sure `cargo` is on your PATH.

   ```sh
   rustup toolchain install stable
   cd <project-root>
   cargo build --release   # or `cargo build` for debug build
   ```

2. **Configuration**

   Create a `.env` file in the project root with your DingTalk robot access
   token:

   ```dotenv
   ACCESS_TOKEN=your_token_here
   ```

   (The code also checks `access_token` for lowercase compatibility.)

3. **Ignored files**

   The tool keeps track of messages it has already sent in `seen.json`, so add
   that file to `.gitignore`:

   ```gitignore
   seen.json
   ```

## Usage

Execute the binary via `cargo run` or the built artifact:

```sh
cargo run --          # runs the debug build
# or
./target/release/ragdexamfetch
```

Pass `--reset` to clear the history before running:

```sh
cargo run -- --reset
```

Each invocation fetches the current list of notices by downloading a small
JavaScript payload from the site, extracting its HTML, and parsing it with the
`scraper` crate.  New titles get sent to DingTalk over a simple JSON POST.  The
`seen.json` history prevents duplicate notifications across multiple runs.

To force a resend of the most recent item, either delete `seen.json` or use
`--reset`.

## Customization

- Modify `src/main.rs` if you need richer DingTalk messages (markdown, links,
  etc.).
- You can schedule the binary using Windows Task Scheduler or any cron-like
  tool for periodic polling.

## Dependencies

All Rust dependencies are declared in `Cargo.toml` (`reqwest`, `scraper`,
`serde`, etc.).  No Python or other runtime is required.

