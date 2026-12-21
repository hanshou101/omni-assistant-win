import React, { useState } from "react";

interface MarkdownRendererProps {
  content: string;
  onCopyText: (text: string, label?: string) => void;
  onOpenExternalUrl: (url: string) => void;
}

type Block =
  | { type: "code"; lang: string; code: string }
  | { type: "math"; latex: string }
  | { type: "table"; headers: string[]; rows: string[][] }
  | { type: "heading"; level: number; text: string }
  | { type: "list"; ordered: boolean; items: string[] }
  | { type: "paragraph"; text: string };

export function parseMarkdownBlocks(markdown: string): Block[] {
  const lines = markdown.replace(/\r\n/g, "\n").split("\n");
  const blocks: Block[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i += 1;
      continue;
    }

    // Fenced code block ```lang
    if (trimmed.startsWith("```")) {
      const lang = trimmed.slice(3).trim();
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) i += 1; // skip closing ```
      blocks.push({ type: "code", lang, code: codeLines.join("\n") });
      continue;
    }

    // Display math block $$ ... $$
    if (trimmed.startsWith("$$")) {
      if (trimmed.length > 4 && trimmed.endsWith("$$")) {
        blocks.push({ type: "math", latex: trimmed.slice(2, -2).trim() });
        i += 1;
        continue;
      }
      const mathLines: string[] = [];
      const firstRest = trimmed.slice(2).trim();
      if (firstRest) mathLines.push(firstRest);
      i += 1;
      while (i < lines.length) {
        const cur = lines[i].trim();
        if (cur.endsWith("$$")) {
          const before = cur.slice(0, -2).trim();
          if (before) mathLines.push(before);
          i += 1;
          break;
        }
        mathLines.push(lines[i]);
        i += 1;
      }
      blocks.push({ type: "math", latex: mathLines.join("\n").trim() });
      continue;
    }

    // Markdown pipe table
    if (
      trimmed.includes("|") &&
      i + 1 < lines.length &&
      /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)+\|?\s*$/.test(lines[i + 1])
    ) {
      const parseCells = (row: string) =>
        row
          .trim()
          .replace(/^\|/, "")
          .replace(/\|$/, "")
          .split("|")
          .map((c) => c.trim());
      const headers = parseCells(lines[i]);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && lines[i].trim().includes("|")) {
        rows.push(parseCells(lines[i]));
        i += 1;
      }
      blocks.push({ type: "table", headers, rows });
      continue;
    }

    // Heading
    const headingMatch = /^(#{1,4})\s+(.*)$/.exec(trimmed);
    if (headingMatch) {
      blocks.push({
        type: "heading",
        level: headingMatch[1].length,
        text: headingMatch[2].trim(),
      });
      i += 1;
      continue;
    }

    // Bullet / ordered list
    const bulletMatch = /^[-*+]\s+(.*)$/.exec(trimmed);
    const orderedMatch = /^\d+\.\s+(.*)$/.exec(trimmed);
    if (bulletMatch || orderedMatch) {
      const ordered = Boolean(orderedMatch);
      const items: string[] = [];
      while (i < lines.length) {
        const cur = lines[i].trim();
        const m = ordered ? /^\d+\.\s+(.*)$/.exec(cur) : /^[-*+]\s+(.*)$/.exec(cur);
        if (!m) break;
        items.push(m[1]);
        i += 1;
      }
      blocks.push({ type: "list", ordered, items });
      continue;
    }

    // Paragraph
    const paraLines: string[] = [line];
    i += 1;
    while (
      i < lines.length &&
      lines[i].trim() !== "" &&
      !lines[i].trim().startsWith("```") &&
      !lines[i].trim().startsWith("$$") &&
      !/^#{1,4}\s+/.test(lines[i].trim()) &&
      !/^[-*+]\s+/.test(lines[i].trim()) &&
      !/^\d+\.\s+/.test(lines[i].trim())
    ) {
      paraLines.push(lines[i]);
      i += 1;
    }
    blocks.push({ type: "paragraph", text: paraLines.join("\n") });
  }

  return blocks;
}

function renderInline(
  text: string,
  onOpenExternalUrl: (url: string) => void,
): React.ReactNode[] {
  const tokenRegex =
    /(`[^`]+`|\$[^$\n]+\$|\*\*[^*]+\*\*|\[[^\]]+\]\(https?:\/\/[^)]+\))/g;
  const parts = text.split(tokenRegex);
  return parts.map((part, idx) => {
    if (!part) return null;
    if (part.startsWith("`") && part.endsWith("`") && part.length >= 2) {
      return (
        <code key={idx} className="md-inline-code">
          {part.slice(1, -1)}
        </code>
      );
    }
    if (part.startsWith("$") && part.endsWith("$") && part.length >= 2) {
      return (
        <code key={idx} className="md-inline-math" title="LaTeX 行内公式">
          {part.slice(1, -1)}
        </code>
      );
    }
    if (part.startsWith("**") && part.endsWith("**") && part.length >= 4) {
      return <strong key={idx}>{part.slice(2, -2)}</strong>;
    }
    const linkMatch = /^\[([^\]]+)\]\((https?:\/\/[^)]+)\)$/.exec(part);
    if (linkMatch) {
      return (
        <button
          key={idx}
          type="button"
          className="md-inline-link"
          onClick={() => onOpenExternalUrl(linkMatch[2])}
        >
          {linkMatch[1]}
        </button>
      );
    }
    return <React.Fragment key={idx}>{part}</React.Fragment>;
  });
}

function CopyableBlockHeader({
  label,
  value,
  onCopyText,
}: {
  label: string;
  value: string;
  onCopyText: (text: string, label?: string) => void;
}) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="md-block-header">
      <span className="md-block-lang">{label}</span>
      <button
        type="button"
        className="md-copy-btn"
        onClick={() => {
          onCopyText(value, label);
          setCopied(true);
          window.setTimeout(() => setCopied(false), 1500);
        }}
      >
        {copied ? "已复制" : "复制"}
      </button>
    </div>
  );
}

export function MarkdownRenderer({
  content,
  onCopyText,
  onOpenExternalUrl,
}: MarkdownRendererProps) {
  const blocks = parseMarkdownBlocks(content);

  return (
    <div className="md-root" data-testid="markdown-renderer">
      {blocks.map((block, idx) => {
        switch (block.type) {
          case "code":
            return (
              <div key={idx} className="md-code-box">
                <CopyableBlockHeader
                  label={block.lang || "code"}
                  value={block.code}
                  onCopyText={onCopyText}
                />
                <pre className="md-pre">
                  <code>{block.code}</code>
                </pre>
              </div>
            );
          case "math":
            return (
              <div key={idx} className="md-math-box" data-testid="latex-block">
                <CopyableBlockHeader
                  label="LaTeX 公式"
                  value={block.latex}
                  onCopyText={onCopyText}
                />
                <pre className="md-math-code">{block.latex}</pre>
              </div>
            );
          case "table":
            return (
              <div key={idx} className="md-table-wrap">
                <table className="md-table">
                  <thead>
                    <tr>
                      {block.headers.map((h, hi) => (
                        <th key={hi}>{renderInline(h, onOpenExternalUrl)}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {block.rows.map((row, ri) => (
                      <tr key={ri}>
                        {row.map((cell, ci) => (
                          <td key={ci}>{renderInline(cell, onOpenExternalUrl)}</td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            );
          case "heading":
            return (
              <div key={idx} className={`md-heading md-h${block.level}`}>
                {renderInline(block.text, onOpenExternalUrl)}
              </div>
            );
          case "list": {
            const ListTag = block.ordered ? "ol" : "ul";
            return (
              <ListTag key={idx} className="md-list">
                {block.items.map((item, li) => (
                  <li key={li}>{renderInline(item, onOpenExternalUrl)}</li>
                ))}
              </ListTag>
            );
          }
          case "paragraph":
            return (
              <p key={idx} className="md-para">
                {renderInline(block.text, onOpenExternalUrl)}
              </p>
            );
        }
      })}
    </div>
  );
}
