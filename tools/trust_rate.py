"""Weekly trust eligibility of merged PRs (X17, ADR 0096)."""

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess


# Before X17 the headings in "Read these" were the only record of these
# distinctions. Unknown headings still rule out trust.
READ_KINDS = {
    "New function: read its contract": "contract_added",
    "New example: check it states what you intend": "contract_added",
    "Contract changed": "contract_changed",
    "Example changed": "contract_changed",
    "Implementation changed where the contract does not decide the result": "behavior_open",
    "Helper changed under contracts that do not decide the outcome": "helper_open",
    "Implementation changed where it acts on the outside world": "io_changed",
    "New helper is not proved": "unproved_obligation",
    "Implementation changed and is not proved": "unproved_obligation",
    "New trusted extern": "extern",
    "Frozen contracts changed": "frozen_spec",
}
APPROVAL = {"public_contract": "contract_changed", "capability": "capability_added"}


def classify(body):
    """Return the recorded level (None for estimates) and distinct blockers."""
    body = body.replace("\r\n", "\n")
    match = re.search(r"^<!-- review-level: (trust|normal|strict) -->$", body, re.M)
    level = match[1] if match else None
    if level == "trust":
        return level, set()
    kinds = re.search(r"^<!-- trust-blockers: ([a-z_0-9 ]+) -->$", body, re.M)
    if kinds and kinds[1].strip():
        return level, set(kinds[1].split())

    reasons = set()
    approval = re.search(r"^<!-- needs-approval: ([a-z_0-9 ]+) -->$", body, re.M)
    if approval:
        reasons.update(APPROVAL.get(k, k) for k in approval[1].split())
    read = re.search(r"^### Read these$", body, re.M)
    if read:
        section = body[read.end():].split("\n### ", 1)[0]
        # Old numbered list, then the X15 list with R ids.
        titles = re.findall(r"^(?:\d+\. \*\*(.+?)\*\*:|- \*\*R\d+\*\* (.+?): `)", section, re.M)
        for old, new in titles:
            title = old or new
            if title.startswith("Capabilities added"):
                reasons.add("capability_added")
            else:
                reasons.add(READ_KINDS.get(title, "read_item"))
        if not titles:
            reasons.add("read_item")
    if level:
        why = re.search(r"^\*\*Review level: .*? Why: (.*)$", body, re.M)
        if why and "files no proof covers:" in why[1]:
            reasons.add("uncovered_file")
        if why and " is at level " in why[1]:
            reasons.add("policy_level")
        if why and "KEI_REVIEW_LEVEL asks for" in why[1]:
            reasons.add("personal_level")
        if not reasons:
            reasons.add("unknown")
    return level, reasons


def reviews(merged, comments):
    latest = {}
    for c in comments:
        if (c["user"]["login"] != "github-actions[bot]"
                or not c["body"].startswith("<!-- kei-review -->")):
            continue
        number = int(c["issue_url"].rsplit("/", 1)[1])
        if number in merged:
            key = (c["updated_at"], c["id"], c["body"])
            if number not in latest or latest[number] < key:
                latest[number] = key
    return {n: classify(body) for n, (_, _, body) in latest.items()}


def api(repo, endpoint, query):
    # gh applies the filter to each page. Only keep the fields we need.
    raw = subprocess.check_output([
        "gh", "api", "--paginate", f"repos/{repo}/{endpoint}",
        "--jq", ".[] | " + query + " | @json",
    ])
    return [json.loads(line) for line in raw.splitlines()]


def rate(eligible, total):
    return f"{eligible}/{total} ({eligible / total:.1%})" if total else "—"


def report(merged, data, repo="keilang/kei-lang"):
    counts = [Counter(), Counter()]
    totals = [0, 0]
    eligible = [0, 0]
    for level, reasons in data.values():
        group = int(level is None)
        totals[group] += 1
        eligible[group] += level == "trust" if level else not reasons
        counts[group].update(reasons)
    recorded, estimated = counts
    all_counts = recorded + estimated
    rows = [
        "| Merged PRs with a CI review | Trust eligible |",
        "|---|---:|",
        f"| Recorded (review-level) | {rate(eligible[0], totals[0])} |",
        f"| Estimated (no review-level) | {rate(eligible[1], totals[1])} |",
        "",
        "| Blocker (PRs, may overlap) | Recorded level | Estimated level |",
        "|---|---:|---:|",
    ]
    for k in sorted(all_counts, key=lambda k: (-all_counts[k], k)):
        rows.append(f"| `{k}` | {recorded[k]} | {estimated[k]} |")
    table = "\n".join(rows)
    doc = [
        "# Trust eligibility of merged PRs",
        "",
        "Generated weekly by `tools/trust_rate.py`. See [ADR 0096](adr/0096-trust-rate.md).",
        "",
        f"Excluded {len(merged) - len(data)} of {len(merged)} merged PRs because they lacked a matching CI review.",
        "Each remaining PR contributes its latest GitHub Actions review. Eligibility measures",
        "whether the change could skip human review, regardless of who approved it.",
        "",
        table,
        "",
        "Recorded rates use the CI review level. Older reviews count as eligible only if",
        "both `needs-approval` and the Read these section are absent. This can overestimate",
        "eligibility because older reviews omit path rules, uncovered files and, before X13,",
        "approval requirements. A dash means there are no reviews in that group.",
        "",
        "Each blocker counts once per PR. Before X17 we infer kinds from approval markers,",
        "item titles and level explanations. `read_item` covers other items to read.",
        "`unknown` means CI recorded a non-trust level without a recognizable reason.",
        "",
        "## Per PR",
        "",
        "| PR | Level | Blockers |",
        "|---:|---|---|",
    ]
    for n, (level, reasons) in sorted(data.items(), reverse=True):
        label = level or ("Estimated non-trust" if reasons else "Estimated trust")
        kinds = ", ".join(f"`{k}`" for k in sorted(reasons))
        doc.append(f"| [#{n}](https://github.com/{repo}/pull/{n}) | {label} | {kinds or '—'} |")
    return "\n".join(doc) + "\n", table


def replace_table(text, table):
    begin, end = "<!-- trust-rate:begin -->", "<!-- trust-rate:end -->"
    if text.count(begin) != 1 or text.count(end) != 1 or text.index(begin) >= text.index(end):
        raise ValueError("expected one pair of trust-rate markers")
    return text.split(begin)[0] + begin + "\n" + table + "\n" + end + text.split(end)[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", default="keilang/kei-lang")
    parser.add_argument("--out", type=Path, default=Path("docs/trust-rate.md"))
    parser.add_argument("--readme", action="append", type=Path)
    args = parser.parse_args()
    merged = set(api(args.repo, "pulls?state=closed&per_page=100",
                     "select(.merged_at != null) | .number"))
    comments = api(args.repo, "issues/comments?per_page=100",
                   'select(.user.login == "github-actions[bot]" and (.body | startswith("<!-- kei-review -->")))'
                   ' | {issue_url, updated_at, id, user: {login: .user.login}, body}')
    doc, table = report(merged, reviews(merged, comments), args.repo)
    updates = {path: replace_table(path.read_text(), table)
               for path in args.readme or [Path("README.md"), Path("README.en.md")]}
    args.out.write_text(doc)
    for path, text in updates.items():
        path.write_text(text)


if __name__ == "__main__":
    main()
