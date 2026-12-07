use super::Git;

const LOCATIONS: [&str; 3] = [".github", "", "docs"];
const NAMES: [&str; 4] = [
    "pull_request_template.md",
    "PULL_REQUEST_TEMPLATE.md",
    "pull_request_template.txt",
    "PULL_REQUEST_TEMPLATE.txt",
];
const DIRECTORIES: [&str; 2] = ["PULL_REQUEST_TEMPLATE", "pull_request_template"];

struct TreeEntry<'a> {
    name: &'a str,
    blob: &'a str,
}

fn regular_blobs(listing: &str) -> impl Iterator<Item = TreeEntry<'_>> {
    listing.split('\0').filter_map(|record| {
        let (header, name) = record.split_once('\t')?;
        let mut parts = header.split_whitespace();
        let mode = parts.next()?;
        let kind = parts.next()?;
        let blob = parts.next()?;
        (matches!(mode, "100644" | "100755")
            && kind == "blob"
            && matches!(blob.len(), 40 | 64)
            && blob.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then_some(TreeEntry { name, blob })
    })
}

impl Git {
    async fn template_tree(&self, tree: &str) -> Option<String> {
        let result = self
            .command(&["ls-tree", "-z", tree])
            .max_output_bytes(100_000)
            .run()
            .await
            .ok()?;
        (!result.stdout_truncated).then(|| result.stdout_text())
    }

    async fn template_blob(&self, id: &str) -> Option<String> {
        let result = self
            .command(&["cat-file", "blob", id])
            .max_output_bytes(8_000)
            .append_truncation_marker()
            .run()
            .await
            .ok()?;
        let text = result.stdout_text().trim().to_owned();
        (!text.is_empty()).then_some(text)
    }

    pub(super) async fn pr_template(&self, reference: &str) -> Option<String> {
        let oid = self.resolve(reference).await.ok()?;
        for location in LOCATIONS {
            let tree = template_treeish(&oid, location);
            if let Some(listing) = self.template_tree(&tree).await {
                let entries: Vec<_> = regular_blobs(&listing).collect();
                for name in NAMES {
                    if let Some(entry) = entries.iter().find(|entry| entry.name == name)
                        && let Some(template) = self.template_blob(entry.blob).await
                    {
                        return Some(template);
                    }
                }
                for entry in entries.iter().filter(|entry| {
                    !NAMES.contains(&entry.name)
                        && NAMES
                            .iter()
                            .any(|name| name.eq_ignore_ascii_case(entry.name))
                }) {
                    if let Some(template) = self.template_blob(entry.blob).await {
                        return Some(template);
                    }
                }
            }
        }
        for location in LOCATIONS {
            for directory in DIRECTORIES {
                let tree = template_treeish(&oid, &format!("{location}/{directory}"));
                let Some(listing) = self.template_tree(&tree).await else {
                    continue;
                };
                let mut template = None;
                for entry in regular_blobs(&listing).filter(|entry| {
                    let name = entry.name.to_ascii_lowercase();
                    name.ends_with(".md") || name.ends_with(".txt")
                }) {
                    if let Some(text) = self.template_blob(entry.blob).await {
                        if template.is_some() {
                            return None;
                        }
                        template = Some(text);
                    }
                }
                if template.is_some() {
                    return template;
                }
            }
        }
        None
    }
}

fn template_treeish(oid: &str, directory: &str) -> String {
    let directory = directory.trim_start_matches('/');
    if directory.is_empty() {
        oid.to_owned()
    } else {
        format!("{oid}:{directory}")
    }
}
