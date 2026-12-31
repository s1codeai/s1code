# Grove

Grove imports line-oriented inventory records from nurseries, field surveys,
and greenhouses. Each record consists of a key, an equals sign, and a value.

Run `cargo run -- fixture/basic.env` to see normalized records on standard
output. Add `--html` to print a standalone report with rejected lines.

See [Input formats](docs/formats.md) and [Report template](docs/report.html).
