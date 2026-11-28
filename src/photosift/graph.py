"""The cleanup workflow as a LangGraph state machine.

    backup → explore → analyse → duplicates → vision → organise → review ⏸ → apply

Each node is checkpointed (SQLite), so a job survives a restart and resumes at the step it was in. `review`
pauses the graph with `interrupt()` until the user has gone through the proposal in the web app; the user's
choices live in the job catalog, and the resume value only says how to apply them.
"""

from __future__ import annotations

import sqlite3
from typing import Any, TypedDict

from langgraph.graph import END, START, StateGraph
from langgraph.types import interrupt

from . import pipeline

# Runtime objects (catalog, open source, progress callbacks) cannot be checkpointed; nodes look them up here.
RUNTIME: dict[str, pipeline.Ctx] = {}

STEPS = ["backup", "explore", "analyse", "duplicates", "prefilter", "vision", "organise", "review", "apply"]


class State(TypedDict, total=False):
    job_id: str
    inventory: dict
    backup: dict
    structure: dict
    analysis: dict
    duplicates: dict
    prefilter: dict
    vision: dict
    proposal: dict
    choice: dict
    result: dict


def _ctx(state: State) -> pipeline.Ctx:
    try:
        return RUNTIME[state["job_id"]]
    except KeyError as exc:
        raise RuntimeError("Job runtime missing: reopen the job to continue") from exc


def node_backup(state: State) -> dict:
    ctx = _ctx(state)
    ctx.report("backup", 0, 0, ctx.t("Listing files…"))
    inv = ctx.catalog.get_meta("inventory") or pipeline.inventory(ctx)
    return {"inventory": inv, "backup": pipeline.run_backup(ctx)}


def node_explore(state: State) -> dict:
    ctx = _ctx(state)
    ctx.report("explore", 0, 1, ctx.t("Exploring the folder structure…"))
    return {"structure": {"done": True, **{k: v for k, v in pipeline.explore(ctx).items() if k != "folders"}}}


def node_analyse(state: State) -> dict:
    return {"analysis": pipeline.analyse_all(_ctx(state))}


def node_duplicates(state: State) -> dict:
    ctx = _ctx(state)
    ctx.report("duplicates", 0, 1, ctx.t("Looking for duplicates…"))
    return {"duplicates": pipeline.find_duplicates(ctx)}


def node_prefilter(state: State) -> dict:
    return {"prefilter": pipeline.run_prefilter(_ctx(state))}


def node_vision(state: State) -> dict:
    return {"vision": pipeline.run_vision(_ctx(state))}


def node_organise(state: State) -> dict:
    ctx = _ctx(state)
    ctx.report("organise", 0, 1, ctx.t("Sorting by date…"))
    totals = pipeline.organise(ctx)
    return {"proposal": {k: totals[k] for k in ("total", "keep", "del", "review", "delete_bytes")}}


def node_review(state: State) -> dict:
    ctx = _ctx(state)
    ctx.report("review", 0, 0, ctx.t("Waiting for your review"))
    choice = interrupt({"proposal": state.get("proposal", {})})
    return {"choice": choice}


def route_after_review(state: State) -> str:
    return "apply" if (state.get("choice") or {}).get("action") == "apply" else END


def node_apply(state: State) -> dict:
    ctx = _ctx(state)
    choice = state["choice"]
    result = pipeline.apply(
        ctx,
        mode=choice.get("mode", "trash"),
        reorganise=bool(choice.get("reorganise")),
        review_as=choice.get("review_as", "keep"),
    )
    return {"result": result}


def build(checkpointer: Any = None):
    g = StateGraph(State)
    for name, fn in [
        ("backup", node_backup),
        ("explore", node_explore),
        ("analyse", node_analyse),
        ("duplicates", node_duplicates),
        ("prefilter", node_prefilter),
        ("vision", node_vision),
        ("organise", node_organise),
        ("review", node_review),
        ("apply", node_apply),
    ]:
        g.add_node(name, fn)
    g.add_edge(START, "backup")
    g.add_edge("backup", "explore")
    g.add_edge("explore", "analyse")
    g.add_edge("analyse", "duplicates")
    g.add_edge("duplicates", "prefilter")
    g.add_edge("prefilter", "vision")
    g.add_edge("vision", "organise")
    g.add_edge("organise", "review")
    g.add_conditional_edges("review", route_after_review, {"apply": "apply", END: END})
    g.add_edge("apply", END)
    return g.compile(checkpointer=checkpointer)


def sqlite_checkpointer(path):
    from langgraph.checkpoint.sqlite import SqliteSaver

    return SqliteSaver(sqlite3.connect(str(path), check_same_thread=False))
