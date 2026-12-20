#!/usr/bin/env python3
import argparse
import json
import os
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

def detect_role(msg):
    """Extract role from nested message structure."""
    if isinstance(msg, dict) and "message" in msg:
        return msg["message"].get("role")
    if isinstance(msg, dict):
        return msg.get("role")
    return None

def extract_text(msg):
    """Extract plain text from a message. Skips thinking blocks and tool calls."""
    if not isinstance(msg, dict):
        return str(msg)
    content = msg.get("message", msg).get("content")
    if content is None:
        return ""
    if isinstance(content, str):
        return content
    parts = []
    for item in content:
        if isinstance(item, dict):
            if item.get("type") in (None, "text") and item.get("text"):
                parts.append(item["text"])
        elif isinstance(item, str):
            parts.append(item)
    return "\n".join(parts)

def read_jsonl(filepath, verbose=False):
    """Read a JSONL file and yield parsed lines."""
    if verbose:
        print(f"[DEBUG] Reading: {filepath}", file=sys.stderr)
    with open(filepath, "r", encoding="utf-8") as f:
        for i, line in enumerate(f, 1):
            line = line.strip()
            if not line:
                continue
            data = json.loads(line)
            if verbose and i <= 2:
                print(f"[DEBUG] Line {i}: {data.get('type', 'unknown')}", file=sys.stderr)
            yield data

def group_into_qa_pairs(messages, verbose=False):
    """Group messages into Q&A pairs: one pair per user message."""
    pairs = []
    current = None
    for msg in messages:
        role = detect_role(msg)
        text = extract_text(msg)
        if role == "user":
            current = {"user_id": msg.get("id", "unknown"), "user_text": text,
                       "assistant_texts": [], "tool_texts": []}
            pairs.append(current)
        elif current is None:
            continue
        elif role == "assistant" and text.strip():
            current["assistant_texts"].append(text)
        elif role == "toolResult" and text.strip():
            current["tool_texts"].append(text)
    if verbose:
        print(f"[DEBUG] Grouped {len(pairs)} Q&A pairs", file=sys.stderr)
    return pairs

def summarize_with_api(pair, api_url, verbose=False):
    """Ask llama-server (OpenAI-compatible) for a one-sentence summary of one Q&A pair. Return str or None."""
    question = (pair.get('user_text') or '')[:1000] or "(no question)"
    answers = pair.get('assistant_texts') or []
    answer = (answers[0] if answers else "(no answer)")[:2000]

    payload = {
        "messages": [
            {"role": "system", "content": "Summarize the Q&A pair in one short sentence."},
            {"role": "user", "content": f"Question: {question}\n\nAnswer: {answer}"},
        ],
        "temperature": 0.0,
        "max_tokens": 120,
        "chat_template_kwargs": {"enable_thinking": False},
    }
    url = api_url.rstrip('/')
    if not url.endswith('/chat/completions'):
        url += '/v1/chat/completions'
    if verbose:
        print(f"[DEBUG] POST {url}", file=sys.stderr)

    req = urllib.request.Request(url, data=json.dumps(payload).encode(), headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=60) as resp:
            data = json.load(resp)
        text = (data["choices"][0]["message"].get("content") or "").strip()
    except Exception as e:
        print(f"[API ERROR] {e}", file=sys.stderr)
        return None
    if verbose:
        print(f"[DEBUG] summary: {text[:60]}", file=sys.stderr)
    return text or None

def generate_summary(pairs, api_url=None, total_chars=None, total_words=None, verbose=False):
    """Generate the summary markdown."""
    if not pairs:
        return "# Prime Agent Session Summary\n\nNo Q&A pairs found."
    
    if verbose:
        print(f"[DEBUG] Generating summary for {len(pairs)} pairs", file=sys.stderr)
    
    if total_chars is None:
        total_chars = sum(len(str(p)) for p in pairs)
    if total_words is None:
        total_words = sum(len(str(p).split()) for p in pairs)

    api_summaries = {}
    if api_url:
        for i, pair in enumerate(pairs, 1):
            if not pair.get('user_text', '').strip():
                continue
            print(f"[INFO] API-summarizing pair {i}/{len(pairs)}", file=sys.stderr)
            text = summarize_with_api(pair, api_url, verbose=verbose)
            if text:
                api_summaries[i] = text
        summary = f"""# Prime Agent Session Summary (API-Enhanced)

**Total Q&A pairs:** {len(pairs)}
**Total characters:** {total_chars}
**Total words:** {total_words}
**API Summaries:** {len(api_summaries)}
---

"""
    else:
        summary = f"""# Prime Agent Session Summary

**Total Q&A pairs:** {len(pairs)}
**Total characters:** {total_chars}
**Total words:** {total_words}
---

"""

    for i, pair in enumerate(pairs, 1):
        user_text = pair.get('user_text', '').strip()
        assistant_texts = pair.get('assistant_texts', [])

        if not user_text:
            continue

        preview = user_text[:100] + "..." if len(user_text) > 100 else user_text
        summary += f"## {i}. {preview}\n\n"
        if i in api_summaries:
            summary += f"**Summary:** {api_summaries[i]}\n\n"
        summary += f"**User ID:** {pair.get('user_id', 'unknown')}\n\n"

        if assistant_texts:
            preview = assistant_texts[0][:300] + "..." if len(assistant_texts[0]) > 300 else assistant_texts[0]
            summary += f"**Assistant 1:** {preview}\n\n"
        
        summary += "\n"

    return summary

def format_markdown(pairs):
    """Format Q&A pairs as markdown."""
    if not pairs:
        return "# Prime Agent Session\n\nNo Q&A pairs found."
    
    output = f"# Prime Agent Session\n\n"
    output += f"**Total Q&A pairs:** {len(pairs)}\n\n"

    for i, pair in enumerate(pairs, 1):
        user_text = pair.get('user_text', '').strip()
        assistant_texts = pair.get('assistant_texts', [])

        if not user_text:
            continue

        output += f"## {i}. {user_text[:200]}...\n\n"
        output += f"**User ID:** {pair.get('user_id', 'unknown')}\n\n"

        if assistant_texts:
            output += f"**Assistant 1:** {assistant_texts[0][:500]}...\n\n"
        
        output += "\n"

    return output

def export_structure(pairs, output_dir):
    """Export structured Q&A data to multiple files."""
    output_dir.mkdir(parents=True, exist_ok=True)
    
    # Main summary
    summary_md = format_markdown(pairs)
    (output_dir / "summary.md").write_text(summary_md, encoding="utf-8")
    
    # Metadata JSON
    metadata = {
        "total_pairs": len(pairs),
        "pairs": pairs
    }
    (output_dir / "metadata.json").write_text(json.dumps(metadata, indent=2), encoding="utf-8")
    
    # Questions directory
    questions_dir = output_dir / "questions"
    questions_dir.mkdir(exist_ok=True)
    for i, pair in enumerate(pairs, 1):
        q_text = pair.get('user_text', '').strip()
        if q_text:
            filename = questions_dir / f"q{i}.txt"
            filename.write_text(q_text, encoding="utf-8")
    
    # Assistant responses directory
    responses_dir = output_dir / "assistant-responses"
    responses_dir.mkdir(exist_ok=True)
    for i, pair in enumerate(pairs, 1):
        assistant_texts = pair.get('assistant_texts', [])
        if assistant_texts:
            filename = responses_dir / f"a{i}.txt"
            filename.write_text(assistant_texts[0], encoding="utf-8")

def copy_to_clipboard(filepath):
    """Copy file contents to the system clipboard (wl-copy, pbcopy or clip)."""
    for tool in ("wl-copy", "pbcopy", "clip"):
        if shutil.which(tool):
            subprocess.run([tool], input=filepath.read_text(encoding="utf-8").encode(), check=True)
            print(f"[INFO] Copied {filepath.name} to clipboard via {tool}", file=sys.stderr)
            return
    print("[WARNING] no clipboard tool found (wl-copy, pbcopy, clip)", file=sys.stderr)


def main():
    parser = argparse.ArgumentParser(prog='prime_agent_session_parser.py')
    subparsers = parser.add_subparsers(dest='command', required=True)

    # Summarize subparser
    summarize_parser = subparsers.add_parser('summarize', help='Summarize a session')
    summarize_parser.add_argument('input', type=Path, help='Input JSONL file')
    summarize_parser.add_argument('-o', '--output', type=Path, default=Path('/tmp/session.md'), help='Output file')
    summarize_parser.add_argument('-a', '--api-url', type=str, default='http://localhost:9931', help='API URL')
    summarize_parser.add_argument('-v', '--verbose', action='store_true', help='Verbose mode')
    summarize_parser.add_argument('-c', '--clipboard', action='store_true', help='Copy to clipboard')

    # Export subparser
    export_parser = subparsers.add_parser('export', help='Export structured data')
    export_parser.add_argument('input', type=Path, help='Input JSONL file')
    export_parser.add_argument('-o', '--output', type=Path, required=True, help='Output directory')
    export_parser.add_argument('-v', '--verbose', action='store_true', help='Verbose mode')

    args = parser.parse_args()

    if args.command == 'summarize':
        print(f"[INFO] Summarizing: {args.input}", file=sys.stderr)
        verbose = getattr(args, 'verbose', False)
        verbose = verbose or os.getenv('DEBUG', '').lower() in ('1', 'true')

        messages = list(read_jsonl(args.input, verbose=verbose))
        pairs = group_into_qa_pairs(messages, verbose=verbose)

        if not pairs:
            print("[WARNING] No Q&A pairs found", file=sys.stderr)
            sys.exit(1)

        summary_md = generate_summary(pairs, api_url=args.api_url, verbose=verbose)
        output_file = args.output

        output_file.parent.mkdir(parents=True, exist_ok=True)
        output_file.write_text(summary_md, encoding='utf-8')

        print(f"Output: {output_file}", file=sys.stderr)
        print(f"Extracted {len(pairs)} Q&A pairs.", file=sys.stderr)

        if getattr(args, 'clipboard', False):
            copy_to_clipboard(output_file)

    elif args.command == 'export':
        verbose = getattr(args, 'verbose', False) or os.getenv('DEBUG', '').lower() in ('1', 'true')

        print(f"[INFO] Exporting: {args.input}", file=sys.stderr)
        messages = list(read_jsonl(args.input, verbose=verbose))
        pairs = group_into_qa_pairs(messages, verbose=verbose)

        if not pairs:
            print("[WARNING] No Q&A pairs found", file=sys.stderr)
            sys.exit(1)

        export_structure(pairs, Path(args.output))
        print(f"Exported to: {args.output}", file=sys.stderr)



if __name__ == '__main__':
    main()
