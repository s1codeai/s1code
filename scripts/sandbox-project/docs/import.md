# Import pipeline

The CLI opens the input file and hands a buffered reader to the importer.
The importer visits each physical line, normalizes valid records, and
collects rejected source text alongside its physical line number. The CLI
chooses a text or HTML renderer after the import completes.

The report template is self-contained and does not load external assets.
