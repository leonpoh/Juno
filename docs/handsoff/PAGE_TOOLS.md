# Page tools: turning pages into agent-friendly tools

Reader mode for agents. Every page becomes short content plus named, typed actions.

## Example

A flight search page becomes:

```
tools:
  search_flights(from: airport, to: airport, depart: date, return?: date, passengers: 1–9)
  sort_results(by: price | duration | departure)
  select_flight(result_id)
content:
  results: table(airline, depart, arrive, stops, price)
```

## MCP tools

- `page_tools(page)` returns the page's tools and content tables.
- `use_tool(page, tool, args)` runs one tool on the real page and returns per-field results and what changed.

## How tools are built

1. **Rules first:** forms become tools from labels, input types, `required`, `min`, `max`, `pattern` and options. Lists become tables. "Load more" and infinite scroll become "get all".
2. **WebMCP first when present:** if the site exposes WebMCP tools, map them directly.
3. **AI once for messy pages:** when rules can't read a page, the agent proposes a mapping once; we save it as a **recipe** for that site.
4. **Verify before reuse:** next visit, check the recipe against the live page; repair or discard if the site changed.

## Executing a tool

Each argument is set through the widget handlers, using BrowserOS's input layer, then read back:

| Widget | Handling |
| --- | --- |
| Text, email, phone | Type, format, read back |
| Dropdown (native or custom) | Open, find option by text or value, pick, read back |
| Search-as-you-type | Type, wait for suggestions, pick the matching one |
| Date and time pickers | Type if accepted, else work the calendar; report blocked dates |
| Checkbox, radio, toggle | Set and confirm |
| Slider, quantity | Keyboard or drag to the exact value |
| File upload | Set the file directly; only files the person allowed |
| Linked fields (country, then state) | Set in order; re-read options after each |
| Password, one-time code, CAPTCHA, card | Never; secrets path or human help |

Fallback ladder: native setter with input and change events, then real typing, then keyboard,
then a cropped screenshot for the agent, then human help.

## Safety

- The tool view is a map, not a replacement: actions always run on the real elements and are verified; the person always sees the real page.
- Recipes are untrusted until verified against the live page; a recipe can never skip an approval rule.
- Recipes contain no personal data.
