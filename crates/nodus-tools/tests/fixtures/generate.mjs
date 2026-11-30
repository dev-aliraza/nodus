// Writes tools.json beside this file from the TypeScript itself, so the Rust
// tests check the board tools' MCP answers byte for byte against 0.9.4's,
// on macOS and on Windows, with the tools added since spliced in (ADDED_*
// below). Every id here is made up.
//
// The committed tools.json was generated from 0.9.4's sources. The Electron
// app has since left this repo, so to regenerate it, point NODUS_V094 at a
// checkout of tag v0.9.4 and run, from this repo's root, with Node 22:
//
//   git worktree add ../nodus-0.9.4 v0.9.4
//   NODUS_V094=../nodus-0.9.4 node --experimental-strip-types crates/nodus-tools/tests/fixtures/generate.mjs
//
// It copies src/main/boardTools.ts and what it imports to a temporary folder,
// swapping only Electron's app and the store for stubs.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
if (!process.env.NODUS_V094) throw new Error('Set NODUS_V094 to a checkout of tag v0.9.4 (see the top of this file)')
const root = path.resolve(process.env.NODUS_V094)

function copy(work, from, name, replacements = []) {
  let source = fs.readFileSync(path.join(root, from), 'utf8')
  for (const [find, to] of replacements) {
    if (!source.includes(find)) throw new Error(`${from} no longer has: ${find}`)
    source = source.replace(find, to)
  }
  fs.writeFileSync(path.join(work, `${name}.mts`), source)
}

/** boardTools.ts as it loads on `platform`. */
async function load(platform) {
  const work = fs.mkdtempSync(path.join(os.tmpdir(), `nodus-tools-${platform}-`))
  copy(work, 'src/shared/types.ts', 'types')
  copy(work, 'src/main/hostProtocol.ts', 'hostProtocol')
  copy(work, 'src/main/viewPage.ts', 'viewPage', [
    [`process.platform === 'win32'`, `${JSON.stringify(platform)} === 'win32'`]
  ])
  copy(work, 'src/main/boardTools.ts', 'boardTools', [
    [`import { app } from 'electron'`, `const app = { getVersion: () => '9.9.9' }`],
    [`from '@shared/types'`, `from './types.mts'`],
    [`from './hostProtocol'`, `from './hostProtocol.mts'`],
    [
      `import { projectIdForSession } from './store'`,
      `const projectIdForSession = (id: string) => (id === 'gone' ? null : 'p1')`
    ],
    [`from './viewPage'`, `from './viewPage.mts'`]
  ])
  const tools = await import(pathToFileURL(path.join(work, 'boardTools.mts')).href)
  const page = await import(pathToFileURL(path.join(work, 'viewPage.mts')).href)
  return { tools, page }
}

/** A value with what JSON.stringify writes in its own way: big and fractional numbers, -0, escapes, empties. */
const AWKWARD = {
  at: 1_700_000_000_000,
  half: 0.5,
  tiny: 1e-7,
  huge: 1e21,
  negativeZero: -0,
  text: 'quote " backslash \\ tab \t newline \n control \u0001 del \u007f é   😀',
  empty: {},
  none: [],
  nested: [{ a: [1, [2, {}]] }],
  nil: null
}

const RUN = 'run-session'
const handlers = {
  isRun: (id) => id === RUN,
  listProjects: () => AWKWARD,
  createProject: () => ({ projectId: 'p3' }),
  findProject: () => 'p1',
  listSessions: () => [],
  archiveSessions: () => ({ archived: [], removed: [], skipped: [] }),
  archiveSelf: () => ({ archiving: 'This session moves to the archive when this turn ends.' }),
  listNotes: () => [],
  createNote: () => ({ noteId: 'n1' }),
  updateNote: () => ({ noteId: 'n1' }),
  listViews: () => [],
  getView: () => ({ id: 'v1' }),
  createView: async () => ({ view_id: 'v1' }),
  updateView: async () => ({ view_id: 'v1', version: 2 })
}

// The board tools have grown since 0.9.4: the drawing tools (TOOL-101 to
// TOOL-115 in spec 04) come after archive_self, in the tool lists and in the
// allow rules, and the instructions end with a few words on them. They are
// written here as the Rust app gives them, and spliced into 0.9.4's answers.
const ADDED_AFTER = 'archive_self'
const ADDED_INSTRUCTIONS = " The board also holds shapes (boxes, ellipses, diamonds, words and emoji stickers) and links, arrows between cards, notes, views and shapes. The user links cards to show how their work relates: list_board shows what is on the board and where, and what this session’s card is linked to. When the user asks for something drawn, laid out, rearranged or linked on the board, use draw_on_board, update_drawing and erase_from_board."
const ADDED_TOOLS = [
  {
    "name": "list_board",
    "description": "Shows what is on this session’s Nodus board and where: the session cards (one of them this session’s), sticky notes, views and shapes, each with its id and its box (x and y are its top left corner in board units, y growing downward), and the links between them. It lists the user’s frames too, named boxes whose contents move with them (what lies in a frame is what has its centre in its box), and groups, things the user glued together, each as the ids in it, and the ink drawn over the board: pen strokes, arrows, boxes and handwritten words, each with its box, what an arrow points from and to, and what a stroke goes around. linked_to_this_session says in words what this session’s card is linked to and from. The user links cards to show how their work relates, so look there to see which work bears on yours. Use it before drawing on the board, rearranging it or linking things on it; to see the pictures and sketches themselves, use look_at_board.",
    "inputSchema": {
      "type": "object",
      "properties": {}
    }
  },
  {
    "name": "look_at_board",
    "description": "Shows this session’s Nodus board as a picture: the cards, notes, views, shapes and links list_board lists, and what words can’t: the pictures on it, the user’s ink (sketches, circles, arrows, handwriting) and how things sit together. Each thing carries a small tag, such as c1 for a card, n2 a note, v3 a view, s4 a shape, p5 a picture, i6 ink, l7 a link and f8 a frame, and tags maps each one to its id for the other board tools. This session’s own card is a dashed outline, so what lies under it shows. Without area or around it shows the whole board; to read small things, look closer with area or around. Use it when the user points at something on the board, asks about a picture or a sketch there, or wants something drawn beside what is there. Returns the picture, the area it shows, its scale (pixels per board unit) and the tags.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "area": {
          "type": "object",
          "description": "The part of the board to show, in board coordinates as list_board gives them.",
          "properties": {
            "x": {
              "type": "number"
            },
            "y": {
              "type": "number"
            },
            "w": {
              "type": "number"
            },
            "h": {
              "type": "number"
            }
          },
          "required": [
            "x",
            "y",
            "w",
            "h"
          ]
        },
        "around": {
          "description": "Shows the space around something instead: the id of a card, note, view, shape, ink stroke or frame from list_board, \"self\" for this session’s card, or a list of them.",
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "array",
              "items": {
                "type": "string"
              }
            }
          ]
        },
        "margin": {
          "type": "number",
          "description": "How much room to show around what around names, in board units. Defaults to 240."
        }
      }
    }
  },
  {
    "name": "draw_on_board",
    "description": "Draws on the user’s Nodus board, as on a whiteboard: boxes, ellipses, diamonds, databases, inputs and outputs, hexagons, words and pictures; links, arrows between them and the cards, notes and views already there; and ink, marks over the board: a circle around something, a line under it, an arrow, a box, words, or a free pen stroke. Use it when the user asks for something drawn, laid out, linked or marked on the board, such as a diagram, a flow, or how pieces of work relate, and on your own when a small sketch, a picture you made (a screenshot, a rendered diagram or chart) or a mark on what you mean would help more than words; keep those small, near your card, and say what you drew. Give shapes’ x and y from the drawing’s own top left: the whole drawing goes in the nearest free spot beside this session’s card, unless at puts it somewhere. Shapes without x and y go in a row, left to right. Outlines can go unfilled, dashed or without an edge, with smaller or bigger words; links curve unless route says otherwise, and can be dashed, with a head at either end and several labels. Ink is placed in board coordinates, or on what it marks. Returns the new shapes’ ids by key (or by their place in shapes, from 0), the new links’ ids, the new ink’s ids, and the area the drawing took.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "shapes": {
          "type": "array",
          "description": "The shapes to draw.",
          "items": {
            "type": "object",
            "properties": {
              "key": {
                "type": "string",
                "description": "A name for the shape in this call, for links to point at it by. Its id comes back under it."
              },
              "kind": {
                "type": "string",
                "enum": [
                  "rect",
                  "ellipse",
                  "diamond",
                  "cylinder",
                  "parallelogram",
                  "hexagon",
                  "text",
                  "image"
                ],
                "description": "rect, ellipse, diamond, cylinder (a database), parallelogram (an input or output) and hexagon are outlines with words inside; text is words on their own; image is a picture from a file."
              },
              "path": {
                "type": "string",
                "description": "An image’s file: the absolute path of a PNG, JPEG, GIF or WebP picture, at most 25 MB. It is copied onto the board."
              },
              "text": {
                "type": "string",
                "description": "The words in it."
              },
              "color": {
                "type": "string",
                "enum": [
                  "graphite",
                  "red",
                  "orange",
                  "green",
                  "blue",
                  "purple"
                ],
                "description": "Its colour. Defaults to graphite."
              },
              "fill": {
                "type": "string",
                "enum": [
                  "soft",
                  "none"
                ],
                "description": "An outline’s fill: soft, a light tint of its colour, or none. Defaults to soft."
              },
              "edge": {
                "type": "string",
                "enum": [
                  "solid",
                  "dashed",
                  "none"
                ],
                "description": "An outline’s edge: solid, dashed or none. Defaults to solid."
              },
              "text_size": {
                "type": "string",
                "enum": [
                  "s",
                  "m",
                  "l"
                ],
                "description": "How big its words are: s, m or l. Defaults to m."
              },
              "bold": {
                "type": "boolean",
                "description": "Whether its words are bold. Defaults to true."
              },
              "x": {
                "type": "number",
                "description": "Its left edge, from the drawing’s left. Give x and y, or neither to put it in the row."
              },
              "y": {
                "type": "number",
                "description": "Its top edge, from the drawing’s top."
              },
              "w": {
                "type": "number",
                "description": "Its width. Defaults to 180 for a rect, an ellipse, a parallelogram or a hexagon, 160 for a diamond, 150 for a cylinder and 220 for text; an image keeps its proportions, at most 480 across by default."
              },
              "h": {
                "type": "number",
                "description": "Its height. Defaults to 90 for a rect, an ellipse, a parallelogram or a hexagon, 110 for a diamond, 100 for a cylinder and 44 for text."
              }
            },
            "required": [
              "kind"
            ]
          }
        },
        "links": {
          "type": "array",
          "description": "Arrows to draw.",
          "items": {
            "type": "object",
            "properties": {
              "from": {
                "type": "string",
                "description": "What the arrow starts at: a key from shapes, the id of a card (its session id), note, view or shape from list_board, or \"self\" for this session’s card."
              },
              "to": {
                "type": "string",
                "description": "What the arrow points at, given the same way."
              },
              "label": {
                "type": "string",
                "description": "A few words on the arrow."
              },
              "labels": {
                "type": "array",
                "items": {
                  "type": "object",
                  "properties": {
                    "text": {
                      "type": "string"
                    },
                    "at": {
                      "type": "number"
                    }
                  },
                  "required": [
                    "text"
                  ]
                },
                "description": "More words along the arrow, after label: each its text and at, how far along it from from (0) to to (1); those without at are spread evenly. At most 12 in all."
              },
              "color": {
                "type": "string",
                "enum": [
                  "graphite",
                  "red",
                  "orange",
                  "green",
                  "blue",
                  "purple"
                ],
                "description": "Its colour. Defaults to graphite."
              },
              "route": {
                "type": "string",
                "enum": [
                  "curved",
                  "elbow",
                  "straight"
                ],
                "description": "How it runs: curved, elbow (straight runs at right angles) or straight. Defaults to curved."
              },
              "start": {
                "type": "string",
                "enum": [
                  "none",
                  "arrow",
                  "open",
                  "dot",
                  "bar"
                ],
                "description": "What’s drawn where it starts: none, arrow (a filled head), open (an open head), dot or bar. Defaults to none."
              },
              "end": {
                "type": "string",
                "enum": [
                  "none",
                  "arrow",
                  "open",
                  "dot",
                  "bar"
                ],
                "description": "What’s drawn where it ends, the same way. Defaults to arrow."
              },
              "dashed": {
                "type": "boolean",
                "description": "A dashed line. Defaults to false."
              }
            },
            "required": [
              "from",
              "to"
            ]
          }
        },
        "ink": {
          "type": "array",
          "description": "Ink marks to draw, in board coordinates as list_board gives them.",
          "items": {
            "type": "object",
            "properties": {
              "kind": {
                "type": "string",
                "enum": [
                  "pen",
                  "arrow",
                  "rect",
                  "text",
                  "circle",
                  "underline"
                ],
                "description": "circle goes around what around names; underline goes under what under names; rect is a box around what around names; arrow runs from from to to; text is words at x and y, or beside something; pen is a free stroke through points."
              },
              "around": {
                "description": "For circle and rect: the id of a card (its session id), note, view, shape, ink stroke or frame from list_board, a key from shapes, or \"self\" for this session’s card, or a list of them.",
                "anyOf": [
                  {
                    "type": "string"
                  },
                  {
                    "type": "array",
                    "items": {
                      "type": "string"
                    }
                  }
                ]
              },
              "under": {
                "description": "For underline: the id of a card (its session id), note, view, shape, ink stroke or frame from list_board, a key from shapes, or \"self\" for this session’s card, or a list of them.",
                "anyOf": [
                  {
                    "type": "string"
                  },
                  {
                    "type": "array",
                    "items": {
                      "type": "string"
                    }
                  }
                ]
              },
              "from": {
                "description": "For arrow: where it starts, the id of a card (its session id), note, view, shape, ink stroke or frame from list_board, a key from shapes, or \"self\" for this session’s card, or a point.",
                "anyOf": [
                  {
                    "type": "string"
                  },
                  {
                    "type": "array",
                    "items": {
                      "type": "number"
                    },
                    "description": "[x, y] in board coordinates."
                  }
                ]
              },
              "to": {
                "description": "For arrow: what it points at, given the same way.",
                "anyOf": [
                  {
                    "type": "string"
                  },
                  {
                    "type": "array",
                    "items": {
                      "type": "number"
                    },
                    "description": "[x, y] in board coordinates."
                  }
                ]
              },
              "text": {
                "type": "string",
                "description": "For text: the words."
              },
              "x": {
                "type": "number",
                "description": "For text: its left edge."
              },
              "y": {
                "type": "number",
                "description": "For text: its top edge."
              },
              "beside": {
                "type": "string",
                "description": "For text instead of x and y: the id of a card (its session id), note, view, shape, ink stroke or frame from list_board, a key from shapes, or \"self\" for this session’s card, to put the words to its right."
              },
              "points": {
                "type": "array",
                "items": {
                  "type": "array",
                  "items": {
                    "type": "number"
                  },
                  "description": "[x, y] in board coordinates."
                },
                "description": "For pen: the points it runs through, 2 to 2000."
              },
              "color": {
                "type": "string",
                "enum": [
                  "graphite",
                  "red",
                  "orange",
                  "green",
                  "blue",
                  "purple"
                ],
                "description": "Its colour. Defaults to graphite."
              },
              "size": {
                "type": "number",
                "description": "How thick, 0.5 to 4. Defaults to 1."
              }
            },
            "required": [
              "kind"
            ]
          }
        },
        "at": {
          "type": "object",
          "description": "Where the drawing’s top left goes, in board coordinates as list_board gives them. Leave it out to put the drawing beside this session’s card.",
          "properties": {
            "x": {
              "type": "number"
            },
            "y": {
              "type": "number"
            }
          },
          "required": [
            "x",
            "y"
          ]
        }
      }
    }
  },
  {
    "name": "update_drawing",
    "description": "Changes what is on the board: a shape’s place, size, words, colour, kind or style, a link’s labels, colour, ends, route, heads or line, and where cards, notes and views are, which it only moves. Positions are board coordinates, as list_board gives them. Use it when the user asks for the board to be changed, rearranged or regrouped, or for something drawn on it to be fixed, and to fix what you drew; change the user’s own only when they ask. Ink isn’t changed: erase it and draw it again. Returns the ids it changed.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "items": {
          "type": "array",
          "description": "Shapes to change, and cards, notes and views to move.",
          "items": {
            "type": "object",
            "properties": {
              "id": {
                "type": "string",
                "description": "The id of a shape, card (its session id), note or view, from list_board."
              },
              "x": {
                "type": "number",
                "description": "Its new left edge."
              },
              "y": {
                "type": "number",
                "description": "Its new top edge."
              },
              "w": {
                "type": "number",
                "description": "A shape’s new width."
              },
              "h": {
                "type": "number",
                "description": "A shape’s new height."
              },
              "text": {
                "type": "string",
                "description": "A shape’s new words."
              },
              "color": {
                "type": "string",
                "enum": [
                  "graphite",
                  "red",
                  "orange",
                  "green",
                  "blue",
                  "purple"
                ],
                "description": "A shape’s new colour."
              },
              "kind": {
                "type": "string",
                "enum": [
                  "rect",
                  "ellipse",
                  "diamond",
                  "cylinder",
                  "parallelogram",
                  "hexagon"
                ],
                "description": "An outline’s new kind. Words on their own and pictures keep theirs."
              },
              "fill": {
                "type": "string",
                "enum": [
                  "soft",
                  "none"
                ],
                "description": "An outline’s new fill."
              },
              "edge": {
                "type": "string",
                "enum": [
                  "solid",
                  "dashed",
                  "none"
                ],
                "description": "An outline’s new edge."
              },
              "text_size": {
                "type": "string",
                "enum": [
                  "s",
                  "m",
                  "l"
                ],
                "description": "A shape’s new size of words."
              },
              "bold": {
                "type": "boolean",
                "description": "Whether a shape’s words are bold."
              }
            },
            "required": [
              "id"
            ]
          }
        },
        "links": {
          "type": "array",
          "description": "Links to change.",
          "items": {
            "type": "object",
            "properties": {
              "id": {
                "type": "string",
                "description": "A link’s id, from list_board or draw_on_board."
              },
              "label": {
                "type": "string",
                "description": "Its first label’s new words, keeping any others. An empty string takes it off."
              },
              "labels": {
                "type": "array",
                "items": {
                  "type": "object",
                  "properties": {
                    "text": {
                      "type": "string"
                    },
                    "at": {
                      "type": "number"
                    }
                  },
                  "required": [
                    "text"
                  ]
                },
                "description": "All its labels, replacing the ones it has, given as in draw_on_board, after label when that’s given too. An empty list takes them all off."
              },
              "color": {
                "type": "string",
                "enum": [
                  "graphite",
                  "red",
                  "orange",
                  "green",
                  "blue",
                  "purple"
                ],
                "description": "Its new colour."
              },
              "from": {
                "type": "string",
                "description": "What it starts at now: the id of a card (its session id), note, view or shape from list_board, or \"self\" for this session’s card."
              },
              "to": {
                "type": "string",
                "description": "What it points at now, given the same way."
              },
              "route": {
                "type": "string",
                "enum": [
                  "curved",
                  "elbow",
                  "straight"
                ],
                "description": "How it runs now."
              },
              "start": {
                "type": "string",
                "enum": [
                  "none",
                  "arrow",
                  "open",
                  "dot",
                  "bar"
                ],
                "description": "What’s drawn where it starts now."
              },
              "end": {
                "type": "string",
                "enum": [
                  "none",
                  "arrow",
                  "open",
                  "dot",
                  "bar"
                ],
                "description": "What’s drawn where it ends now."
              },
              "dashed": {
                "type": "boolean",
                "description": "Whether the line is dashed now."
              }
            },
            "required": [
              "id"
            ]
          }
        }
      }
    }
  },
  {
    "name": "erase_from_board",
    "description": "Takes shapes, links and ink off the board. A shape’s links go with it. Cards, notes and views can’t be erased. Use it when the user asks for something drawn on the board to go, and to take away what you drew once it’s no longer needed; erase the user’s own only when they ask. Returns what was erased, and what was skipped and why.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "ids": {
          "type": "array",
          "items": {
            "type": "string"
          },
          "description": "Ids of shapes, links and ink, from list_board, look_at_board or draw_on_board."
        }
      },
      "required": [
        "ids"
      ]
    }
  }
]

/** An answer of 0.9.4's with the tools added since. */
function withAdded(answer) {
  const reply = JSON.parse(answer)
  const result = reply.result
  if (typeof result.instructions === 'string') result.instructions += ADDED_INSTRUCTIONS
  if (Array.isArray(result.tools)) {
    const at = result.tools.findIndex((t) => t.name === ADDED_AFTER) + 1
    result.tools.splice(at, 0, ...ADDED_TOOLS)
  }
  return JSON.stringify(reply)
}

function rulesWithAdded(rules) {
  const at = rules.indexOf(`mcp__nodus__${ADDED_AFTER}`) + 1
  return [...rules.slice(0, at), ...ADDED_TOOLS.map((t) => `mcp__nodus__${t.name}`), ...rules.slice(at)]
}

const out = {}
for (const platform of ['darwin', 'win32']) {
  const { tools, page } = await load(platform)
  tools.configureBoardTools(handlers)
  const answer = async (sessionId, message) => JSON.stringify(await tools.answerMcp(sessionId, message))
  out[platform] = {
    viewGuide: page.VIEW_GUIDE,
    initialize: withAdded(await answer('s1', { jsonrpc: '2.0', id: 1, method: 'initialize', params: {} })),
    initializeAsked: withAdded(
      await answer('s1', { id: 'one', method: 'initialize', params: { protocolVersion: '2025-03-26' } })
    ),
    toolsListSession: withAdded(await answer('s1', { id: 2, method: 'tools/list' })),
    toolsListRun: withAdded(await answer(RUN, { id: 3, method: 'tools/list' })),
    noId: await answer('s1', { method: 'ping' }),
    nullId: await answer('s1', { id: null, method: 'ping' }),
    unknown: await answer('s1', { id: 4, method: 'resources/list' }),
    pretty: await answer('s1', { id: 5, method: 'tools/call', params: { name: 'list_projects' } }),
    unknownTool: await answer('s1', { id: 6, method: 'tools/call', params: {} }),
    gone: await answer('gone', { id: 7, method: 'tools/call', params: { name: 'list_notes', arguments: [] } })
  }
  out.mcpConfig = tools.BOARD_MCP_CONFIG
  out.toolRules = rulesWithAdded(tools.BOARD_TOOL_RULES)
}

fs.writeFileSync(path.join(here, 'tools.json'), JSON.stringify(out, null, 2) + '\n')
console.log('wrote tools.json')
