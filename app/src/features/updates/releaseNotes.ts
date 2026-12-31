const attribution = /\s+by (@\S+) in (https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/pull\/(\d+))\s*$/i;
const changelog = /^\*\*Full Changelog\*\*:\s*(https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/compare\/[^\s()]+)\s*$/i;

export function releaseMarkdown(notes: string): string {
  return notes.split(/\r?\n/).map((line) => line
    .replace(attribution, " by $1 [#$3]($2)")
    .replace(changelog, "[Full Changelog]($1)")).join("\n");
}
