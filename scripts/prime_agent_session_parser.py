#!/usr/bin/env python3
from pathlib import Path
import json
import argparse
import asyncio
import subprocess
import requests
import sys
import tempfile

try:
    import clipboard
    HAS_CLIPBOARD = True
except ImportError:
    HAS_CLIPBOARD = False

def detect_role(msg):
    """Extract role from nested message structure."""
    if isinstance(msg, dict) and "message" in msg:
        return msg["message"].get("role")
    if isinstance(msg, dict):
        return msg.get("role")
    return None

def extract_text(msg):
    """Extract text content from a message."""
    if not isinstance(msg, dict) or "message" not in msg:
        return str(msg)
    msg_content = msg["message"].get("content")
    if msg_content is None:
        return ""
    if isinstance(msg_content, list):
        return " ".join(str(item) for item in msg_content)
    return str(msg_content)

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
                print(f"[DEBUG] Line {i}: {data.get('type', 'unknown')}")
            yield data

def group_into_qa_pairs(messages, verbose=False):
    """Group messages into Q&A pairs."""
    pairs = []
    current_pair = None
    for msg in messages:
        role = detect_role(msg)
        text = extract_text(msg)
        if role == "user":
            if current_pair:
                # Close previous pair by ensuring it has assistant_texts
                if "assistant_texts" not in current_pair:
                    current_pair["assistant_texts"] = []
            current_pair = {"user_text": text, "assistant_texts": []}
        elif role == "assistant":
            if current_pair:
                current_pair["assistant_texts"].append(text)
        elif role == "toolResult" and current_pair:
            if "tool_texts" not in current_pair:
                current_pair["tool_texts"] = []
            current_pair["tool_texts"].append(text)
    if current_pair:
        pairs.append(current_pair)
    if verbose:
        print(f"[DEBUG] Grouped {len(pairs)} Q&A pairs", file=sys.stderr)
    return pairs

def summarize_with_api(pairs, api_url=None, verbose=False):
    """Send Q&A pairs to llama-server for summarization."""
    if not pairs:
        return []
    
    if verbose:
        print(f"[DEBUG] Calling summarize_with_api with {len(pairs)} pairs", file=sys.stderr)
    
    first_pair = pairs[0]
    user_text = first_pair.get('user_text', '')
    question = user_text[:200] if user_text else "Summarize this conversation"
    
    system_prompt = "You are a summarization assistant. Extract the essence of each Q&A pair concisely."
    
    assistant_responses = first_pair.get('assistant_texts', [])
    response_text = ' '.join(assistant_responses[:1]) if assistant_responses else "Response unavailable"
    
    message_content = f"Q&A Pair to summarize: Question: {question} Answer: {response_text}"
    
    messages = [
        {"role": "system", "content": system_prompt},
        {"role": "user", "content": message_content}
    ]

    payload = {"model": "llama3.2", "messages": messages, "temperature": 0.0}

    try:
        if verbose:
            print(f"[DEBUG] Sending to {api_url} with payload: {json.dumps(payload, indent=2)}", file=sys.stderr)
        response = requests.post(api_url, json=payload, timeout=30)
        if verbose:
            print(f"[DEBUG] API response status: {response.status_code}", file=sys.stderr)
        response.raise_for_status()
        data = response.json()
        content = data.get("choices", [{}])[0].get("message", {}).get("content", "")
        sentences = content.split(".")
        if sentences and "." in content:
            summary = sentences[0].strip() + "."
        else:
            summary = (content or "Summary unavailable")[:100]
        if verbose:
            print(f"[DEBUG] API summary: {summary[:50]}...", file=sys.stderr)
        return [summary]
    except Exception as e:
        print(f"[API ERROR] {e}", file=sys.stderr)
        return []

def generate_summary(pairs, api_url=None, total_chars=None, total_words=None, verbose=False):
    """Generate the summary markdown."""
    if not pairs:
        return "# Prime Agent Session Summary\n\nNo Q&A pairs found."
    
    if verbose:
        print(f"[DEBUG] Generating summary for {len(pairs)} pairs", file=sys.stderr)
    
    total_chars = sum(len(str(p)) for p in pairs)
    total_words = sum(len(str(p).split()) for p in pairs)
    
    # Use API if URL provided
    if api_url:
        summaries = []
        for i, pair in enumerate(pairs):
            if verbose and i % 10 == 0:
                print(f"[DEBUG] API-summarizing pair {i+1}/{len(pairs)}", file=sys.stderr)
            summaries.append(summarize_with_api([pair], api_url=api_url, verbose=verbose))
        if verbose:
            print(f"[DEBUG] API summaries generated: {len(summaries)}", file=sys.stderr)
        summary = f"""# Prime Agent Session Summary (API-Enhanced)

**Total Q&A pairs:** {len(pairs)}
**Total characters:** {total_chars}
**Total words:** {total_words}
**API Summaries:** {len(summaries)}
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

        if api_url:
            summary += f"## {i}. [Summarized via API]\n\n"
        else:
            preview = user_text[:100] + "..." if len(user_text) > 100 else user_text
            summary += f"## {i}. {preview}\n"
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
    """Copy file contents to clipboard."""
    if not HAS_CLIPBOARD:
        print("[WARNING] clipboard module not available", file=sys.stderr)
        return
    
    try:
        clipboard.copy(filepath.read_text(encoding="utf-8"))
        print(f"[INFO] Copied {filepath.name} to clipboard")
    except Exception as e:
        print(f"[ERROR] Clipboard failed: {e}", file=sys.stderr)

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
        DEBUG = verbose or os.getenv('DEBUG', '').lower() in ('1', 'true')

        messages = list(read_jsonl(args.input))
        pairs = group_into_qa_pairs(messages)

        if not pairs:
            print("[WARNING] No Q&A pairs found", file=sys.stderr)
            sys.exit(1)

        global url
        url = args.api_url

        summary_md = generate_summary(pairs, api_url=args.api_url)
        output_file = args.output

        output_file.parent.mkdir(parents=True, exist_ok=True)
        output_file.write_text(summary_md, encoding='utf-8')

        print(f"Output: {output_file}", file=sys.stderr)
        print(f"Extracted {len(pairs)} Q&A pairs.", file=sys.stderr)

        if getattr(args, 'clipboard', False):
            copy_to_clipboard(output_file)

    elif args.command == 'export':
        verbose = getattr(args, 'verbose', False)

        print(f"[INFO] Exporting: {args.input}", file=sys.stderr)
        messages = list(read_jsonl(args.input))
        pairs = group_into_qa_pairs(messages)

        if not pairs:
            print("[WARNING] No Q&A pairs found", file=sys.stderr)
            sys.exit(1)

        export_structure(pairs, Path(args.output))
        print(f"Exported to: {args.output}", file=sys.stderr)



if __name__ == '__main__':
    main()
