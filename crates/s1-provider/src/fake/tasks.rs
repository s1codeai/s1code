use super::*;
use serde_json::{Value, json};

const SLOW: Duration = Duration::from_secs(3);
const DRAG: &str = "@you Drag it once yourself, does it feel right?";

fn conditions(page: &str) -> usize {
    page.lines()
        .filter(|line| line.trim_start().starts_with("- [ ] "))
        .count()
}

fn ids(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("ptk_") && !line.contains(' '))
        .collect()
}

fn sample(said: &str) -> Value {
    json!([
        {
            "title": "Search drops the first letter", "said": [said], "area": ["src/search"], "weight": "light",
            "body": "The search starts while you are still choosing a character, so the first one is lost. The box in the settings is a copy of the same code.\n\n- [ ] Type ten words with the keyboard of another language, none loses a letter\n- [ ] The search box in the settings behaves the same"
        },
        {
            "title": "The sidebar jumps while you drag it", "said": [said], "area": ["src/sidebar"],
            "body": format!("At its narrowest the sidebar jumps to 160 instead of stopping at 180.\n\n- [ ] Drag to the narrowest and back, nothing jumps\n- [ ] {DRAG}")
        },
        {
            "title": "Settings open half a second late", "said": [said], "area": ["src/settings"],
            "body": "Opening takes 420 ms, nearly all of it for the model list, which is read again every time.\n\n- [ ] From press to usable in at most 100 ms, median of 20\n- [ ] The model list is still fresh"
        },
        {
            "title": "Links are too dark in dark mode", "said": [said], "area": ["src/theme"], "weight": "light",
            "body": "The contrast is 1.6, which is hard to read.\n\n- [ ] Contrast is at least 4.5"
        },
        {
            "title": "Save a chat to a file", "said": [said], "area": ["src/export"],
            "body": "There is no way to take a chat out of the app yet.",
            "question": {
                "title": "What should happen to pictures?", "detail": "Chats often hold screenshots, and one Markdown file cannot carry them.",
                "options": [
                    { "label": "Save a folder with the pictures in it" },
                    { "label": "Text only, one file" }
                ]
            }
        },
        {
            "title": "A new app icon", "said": [said], "idea": true, "reads": true,
            "body": "You said later.\n\n- [ ] Three drawings at three sizes\n- [ ] @you Which one fits?"
        },
        {
            "title": "One search box instead of two copies", "said": [said], "idea": true, "area": ["src/search"],
            "body": "The main search and the one in the settings are two copies.\n\n- [ ] One piece of code serves both"
        }
    ])
}

impl Turn<'_> {
    pub(super) async fn list(&mut self) -> Result<(), Stop> {
        if self.prompt.contains("The user wrote this on the list") {
            return self.complete_notes().await;
        }
        let reviews = ["[s1code: the change is on", "What the author handed in:"];
        if self.prompt.contains("The author changed it.")
            || reviews.iter().any(|mark| self.prompt.contains(mark))
        {
            return self.check_task().await;
        }
        let works = [
            "Another model checked your work",
            "The page changed.",
            "Your turn ended without",
        ];
        if conditions(self.prompt) > 0 || works.iter().any(|mark| self.prompt.contains(mark)) {
            return self.do_task().await;
        }
        if self.prompt.contains("What it handed in:") {
            return self.message("NO_REPLY").await;
        }
        if self.prompt.contains("is stuck (") {
            return self.message("One task is stuck. Its page says why.").await;
        }
        if self.n > 1 {
            return self.message("It is on the list.").await;
        }
        let said = self
            .prompt
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .unwrap_or_default()
            .to_owned();
        let add = json!({ "action": "add", "tasks": sample(&said) });
        self.mcp_call("project_tasks", add).await?;
        self.message("Four of them have started. The icon is kept as an idea, and one needs a word from you.")
            .await
    }

    async fn complete_notes(&mut self) -> Result<(), Stop> {
        let notes = self.prompt.rsplit("The user wrote this on the list").next();
        let notes = notes.unwrap_or_default();
        for id in ids(notes) {
            let page = notes.split(id).nth(1).unwrap_or_default();
            let words: Vec<String> = page
                .split("\n\n---")
                .next()
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with("# "))
                .map(str::to_owned)
                .collect();
            let several = words.len() > 1 && !notes.contains("do not split it");
            let args = if several {
                let parts: Vec<Value> = words
                    .iter()
                    .map(|line| {
                        json!({
                            "title": line.chars().take(60).collect::<String>(), "said": [line],
                            "body": "- [ ] One picture before and one after", "area": [line]
                        })
                    })
                    .collect();
                json!({ "action": "add", "from": id, "tasks": parts })
            } else {
                json!({
                    "action": "write", "id": id, "area": [format!("src/{id}")],
                    "edits": [{ "text": "Found in `src/app`.\n\n- [ ] One picture before and one after\n- [ ] A new test that failed before" }]
                })
            };
            self.pause().await?;
            self.mcp_call("project_tasks", args).await?;
        }
        self.message("NO_REPLY").await
    }

    async fn do_task(&mut self) -> Result<(), Stop> {
        let count = conditions(self.prompt);
        let steps = ["Read the code", "Make the change", "Check it"];
        let proof = "Ran it ten times, nothing was lost";
        self.progress(&steps, 0);
        self.pause_for(SLOW).await?;
        self.progress(&steps, 1);
        if count > 1 {
            let first = json!({ "checks": [{ "n": 1, "met": true, "proof": proof }] });
            self.mcp_call("project_report", first).await?;
        }
        self.pause_for(SLOW).await?;
        self.progress(&steps, 3);
        let mut checks: Vec<Value> = (1..=count)
            .map(|n| json!({ "n": n, "met": true, "proof": proof }))
            .collect();
        if self.prompt.contains(DRAG) {
            let path = self.cwd.join("Sidebar.svg");
            tokio::fs::write(&path, orchestration::bars(&[180, 320, 180]))
                .await
                .map_err(|_| Stop::Exit)?;
            self.mcp_call("project_files", json!({ "action": "save", "path": path }))
                .await?;
            tokio::fs::remove_file(&path)
                .await
                .map_err(|_| Stop::Exit)?;
            checks[count - 1]["proof"] = json!("Sidebar.svg shows its width while dragging");
        }
        let last = json!({
            "outcome": "done", "checks": checks,
            "summary": "It works as the page asks. The numbers are below each condition.",
            "found": []
        });
        self.mcp_call("project_report", last).await?;
        self.message("Every condition is met.").await
    }

    async fn check_task(&mut self) -> Result<(), Stop> {
        self.pause_for(SLOW).await?;
        let checks: Vec<Value> = self
            .prompt
            .lines()
            .filter(|line| line.trim_start().starts_with("- [ ] "))
            .enumerate()
            .filter(|(_, line)| !line.contains("@you"))
            .map(|(at, _)| json!({ "n": at + 1, "met": true, "proof": "Repeated it, same result" }))
            .collect();
        self.mcp_call(
            "project_report",
            json!({ "outcome": "done", "checks": checks }),
        )
        .await?;
        self.message("Checked every condition.").await
    }
}
