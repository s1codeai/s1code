---
title: Import guide
owner: Records
---

# Import guide

[Diagrams](#diagrams) · [Formulas](#formulas) · [Notes](#notes)

## Headings

### Level three

#### Level four

##### Level five

###### Level six

## Text

**Bold**, *italic*, ***both***, ~~removed~~, `inline code` and a [link](https://example.org/guide).
A line that ends with two spaces breaks here.  
This is the next line. Plain addresses link too: https://example.org/import and www.example.org.

Press <kbd>Ctrl</kbd> + <kbd>K</kbd>. Water is H<sub>2</sub>O and area is m<sup>2</sup>.<br>After a break, <mark>marked</mark> and <u>underlined</u>.

Short codes: :rocket: :white_check_mark: :warning: :+1: but not `:rocket:`, 10:30:45 or :unknown_code:.

A sentence with a footnote[^format] and another one[^long].

[^format]: Each record is a key, an equals sign and a value.
[^long]: Values may contain **markup** and `code`.

## Lists

- First
  - Second level
    - Third level
- Last

3. Starts at three
4. Continues
   1. Nested number

- [x] Read records
- [ ] Report duplicates
  - [x] Keep line numbers

## Tables

| Left | Center | Right |
| :--- | :----: | ----: |
| key | `=` | 12 |
| long value | **bold** | 1,024 |

| Nursery | Field | Greenhouse | Import status | Rejected lines | Last successful import | Responsible team | Remarks for the next review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| North | 12 | 4 | Complete | 0 | Thursday 09:15 | Records | Nothing left to check |
| South | 8 | 11 | Waiting | 3 | Wednesday 17:40 | Field survey | Three lines have no separator |

## Code

```rust
fn parse(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.trim()))
}
```

```diff
- key=value
+ key = value
```

    indented code

## Quotes

> A quote with **bold** text.
>
> > A nested quote.

> [!NOTE]
> Blank lines are skipped.

> [!TIP]
> Trim both sides.

> [!IMPORTANT]
> Keys are unique.

> [!WARNING]
> Later values win.

> [!CAUTION]
> This cannot be undone.

## Formulas

The scan is $O(n \log n)$ and a coffee costs $5 or $6.

$$
\sum_{i=1}^{n} \frac{1}{i^2} \le \frac{\pi^2}{6}
$$

```math
\begin{pmatrix} a & b \\ c & d \end{pmatrix}
```

$$
\unknowncommand{x}
$$

## Images

![Record flow](images/flow.svg)

<img src="images/flow.svg" width="120" alt="Small record flow">

<svg xmlns="http://www.w3.org/2000/svg" width="180" height="40" viewBox="0 0 180 40" role="img" aria-label="Inline drawing">
  <rect width="180" height="40" rx="8" fill="#2f7d5b"/>
  <text x="90" y="26" fill="#fff" font-family="sans-serif" font-size="15" text-anchor="middle">Inline SVG</text>
</svg>

<img src="images/missing.png" alt="A picture that does not exist">

## HTML

<details>
<summary>More about records</summary>

Hidden **Markdown** with a list:

- one
- two

</details>

<div align="center">

**Centered** text

</div>

<p align="right">Right aligned</p>

<table>
  <tr><th>Key</th><th>Value</th></tr>
  <tr><td colspan="2">Spans both columns</td></tr>
</table>

<video src="images/tour.mp4" controls></video>

<script>document.title = "changed by Markdown"</script>

<iframe src="https://example.org/embedded"></iframe>

## Diagrams

```mermaid
flowchart LR
  A[Read line] --> B{Has =}
  B -->|yes| C[(Store)]
  B -->|no| D[Report]
```

```mermaid
sequenceDiagram
  participant N as Nursery
  participant G as Grove
  N->>G: records
  G-->>N: rejected lines
```

```mermaid
classDiagram
  class Record {
    +key
    +value
  }
  Import --> Record
```

```mermaid
stateDiagram-v2
  [*] --> Waiting
  Waiting --> Reading
  Reading --> [*]
```

```mermaid
erDiagram
  NURSERY ||--o{ RECORD : sends
```

```mermaid
gantt
  dateFormat YYYY-MM-DD
  section Import
  Read :a, 2026-01-01, 3d
  Check :after a, 2d
```

```mermaid
pie title Records
  "Valid" : 80
  "Rejected" : 20
```

```mermaid
gitGraph
  commit
  branch survey
  commit
  checkout main
  merge survey
```

```mermaid
mindmap
  root((Grove))
    Nursery
    Field
    Greenhouse
```

```mermaid
architecture-beta
  group api(cloud)[Import]
  service db(database)[Records] in api
  service web(server)[Reader] in api
  db:L -- R:web
```

```mermaid
timeline
  title Imports
  Spring : Nursery
  Summer : Field
```

```mermaid
quadrantChart
  x-axis Small --> Large
  y-axis Rare --> Frequent
  Nursery: [0.3, 0.6]
```

```mermaid
xychart-beta
  x-axis [Spring, Summer, Autumn]
  bar [3, 6, 9]
```

```mermaid
flowchart LR
  F["$$\frac{a}{b}$$"] --> G[Result]
```

```mermaid
this is not a diagram
```

## Notes

The last section. [Back to the top](#import-guide)

---

End of the guide.
