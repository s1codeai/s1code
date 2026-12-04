# Input formats

Blank physical lines are skipped. Padding around the key and value is
trimmed. An empty value represents a record whose value has been cleared.
The first equals sign separates the key from its value.

Reports refer to physical line numbers, including blank lines. A record
without an equals sign is rejected and quoted verbatim in the report.
