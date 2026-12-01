import assert from "node:assert/strict";
import test from "node:test";
import { WORKSPACE_GROUPS, WORKSPACE_VIEWS, workspaceViewFromHash, workspaceViewInfo } from "../lib/workspace-navigation.ts";

test("workspace navigation has eight unique, allowlisted destinations", () => {
  assert.deepEqual(WORKSPACE_GROUPS.map(group=>group.label), ["Workspace","Intelligence","System"]);
  assert.equal(WORKSPACE_VIEWS.length, 8);
  assert.equal(new Set(WORKSPACE_VIEWS.map(view=>view.id)).size, 8);
  for (const view of WORKSPACE_VIEWS) {
    assert.equal(workspaceViewFromHash("#"+view.id),view.id);
    assert.equal(workspaceViewInfo(view.id).label,view.label);
  }
});
test("empty, malformed, external or unknown fragments fall back to Overview", () => {
  for (const hash of ["", "#", "#unknown", "#__proto__", "#%61ccounts", "#/accounts", "#https://example.invalid", "#accounts?private=true", "accounts", "#Accounts"]) {
    assert.equal(workspaceViewFromHash(hash), "overview");
  }
});
