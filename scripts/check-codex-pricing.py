#!/usr/bin/env python3
"""Compare the checked-in rates with OpenAI's public Standard pricing."""
import csv
import pathlib
import sys
import urllib.request

MODEL_SOURCE = "https://developers.openai.com/api/docs/models/{model}.md"
SOURCE = "https://developers.openai.com/api/docs/pricing.md"
TABLE = pathlib.Path(__file__).resolve().parents[1] / "crates/harness/src/codex_pricing.csv"


def public_rates(markdown):
    standard = markdown.split("### Standard pricing data", 1)[1].split("\nBatch\n", 1)[0]
    specialized = markdown.split("Specialized models", 1)[1].split("| Codex |", 1)[1]
    codex = specialized.splitlines()[0]
    rates = {}
    for line in [*standard.splitlines(), "|" + codex]:
        fields = [field.strip() for field in line.split("|")[1:-1]]
        if not fields or not fields[0].startswith("gpt-") or fields[3] == "-":
            continue
        model = fields[0].split()[0]
        indices = (1, 3, 2, 6, 8, 7) if len(fields) == 11 else (1, 3, 2)
        rates[model] = [float(fields[i].removeprefix("$")) for i in indices]
    return rates


def fetch(url):
    with urllib.request.urlopen(url, timeout=30) as response:
        return response.read().decode()


def main():
    published = public_rates(fetch(SOURCE))
    checked = {row[0]: list(map(float, row[1:]))
               for row in csv.reader(TABLE.read_text().splitlines())
               if row and not row[0].startswith("#")}
    for model in checked.keys() - published.keys():
        section = fetch(MODEL_SOURCE.format(model=model)).split("### Text tokens", 1)[1]
        rows = [line.split("|") for line in section.split("\n##", 1)[0].splitlines() if line.startswith("|")]
        rates = {row[1].strip(): row[2].strip() for row in rows}
        published[model] = [float(rates[key].removeprefix("$")) for key in ("Input", "Cached input", "Output")]
    new = sorted(model for model in published.keys() - checked.keys() if model.startswith(("gpt-5", "gpt-6")))
    if new:
        sys.exit(f"Published GPT-5/6 rates missing from the table: {', '.join(new)}")
    differences = [f"{model}: checked in {checked[model]}, published {published.get(model)}"
                   for model in checked if checked[model] != published.get(model)]
    if not checked or differences:
        sys.exit("\n".join(differences) or "Empty rate table")
    print(f"Verified {len(checked)} models against OpenAI Standard pricing and model pages")


if __name__ == "__main__":
    main()
