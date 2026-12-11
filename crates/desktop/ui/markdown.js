// Small, safe Markdown renderer for agent replies: escapes all HTML first, then adds code blocks, inline code,
// bold, headings, lists and paragraphs. No external code is loaded (the window's CSP forbids it).
(function () {
  function esc(s) {
    return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  }
  function inline(s) {
    return s
      .replace(/`([^`\n]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*\n]+)\*\*/g, "<b>$1</b>");
  }
  window.renderMarkdown = function (src) {
    const blocks = [];
    // fenced code first, so nothing inside is touched
    let text = src.replace(/```[^\n]*\n([\s\S]*?)(```|$)/g, function (_, code) {
      blocks.push("<pre><code>" + esc(code.replace(/\n$/, "")) + "</code></pre>");
      return "\u0000" + (blocks.length - 1) + "\u0000";
    });
    text = esc(text);
    const out = [];
    let list = null;
    for (const raw of text.split("\n")) {
      const line = raw.trimEnd();
      const code = line.match(/^\u0000(\d+)\u0000$/);
      const bullet = line.match(/^\s*[-*] (.*)$/);
      const num = line.match(/^\s*(\d+)[.)] (.*)$/);
      const head = line.match(/^(#{1,3}) (.*)$/);
      if ((bullet || num) && !code) {
        const tag = bullet ? "ul" : "ol";
        // keep the source's numbers: models often separate "1." "2." items with paragraphs, which would restart at 1
        if (!list || list.tag !== tag) { if (list) out.push("</" + list.tag + ">"); out.push("<" + tag + (num ? ` start="${+num[1]}"` : "") + ">"); list = { tag }; }
        out.push("<li>" + inline(bullet ? bullet[1] : num[2]) + "</li>");
        continue;
      }
      if (list) { out.push("</" + list.tag + ">"); list = null; }
      if (code) out.push(blocks[+code[1]]);
      else if (head) out.push("<h3>" + inline(head[2]) + "</h3>");
      else if (line.trim() === "") out.push("");
      else out.push("<p>" + inline(line) + "</p>");
    }
    if (list) out.push("</" + list.tag + ">");
    return out.join("\n").replace(/\u0000(\d+)\u0000/g, (_, i) => blocks[+i]);
  };
})();
