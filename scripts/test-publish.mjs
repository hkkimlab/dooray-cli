import assert from "node:assert/strict";
import { test } from "node:test";
import { release } from "./publish.mjs";
import { name, version, platforms, manifest } from "./packages.mjs";

const files = [...platforms.map((p) => name + "-" + p), name].map((pkg) => ({
  name: pkg,
  integrity: "mock-" + pkg,
}));
function registry() {
  const published = [];
  const packages = new Map();
  function register(file) {
    packages.set(file.name, {
      "dist-tags": { latest: version },
      versions: {
        [version]: {
          name: file.name,
          version,
          dist: { integrity: file.integrity },
          optionalDependencies: manifest.optionalDependencies,
        },
      },
    });
  }
  return {
    published,
    register,
    packages,
    lookup: async (pkg) => packages.get(pkg),
    publish: async (file) => {
      published.push(file.name);
      register(file);
    },
    pause: async () => {},
  };
}
test("reuse identical artifacts and publish main last", async () => {
  const r = registry();
  r.register(files[1]);
  await release(files, r);
  assert.deepEqual(
    r.published,
    files.filter((f) => f !== files[1]).map((f) => f.name),
  );
});
test("preflight refuses any existing conflict before a write", async () => {
  const r = registry();
  r.register({ ...files.at(-1), integrity: "wrong" });
  await assert.rejects(release(files, r), /integrity/);
  assert.equal(r.published.length, 0);
});
test("missing distribution prevents main publication", async () => {
  const r = registry();
  await assert.rejects(
    release(files, { ...r, lookup: async () => undefined }),
    /unavailable/,
  );
  assert.deepEqual(r.published, [files[0].name]);
});
test("latest must resolve to the verified candidate", async () => {
  const r = registry();
  r.register(files[0]);
  r.packages.get(files[0].name)["dist-tags"].latest = "0.1.0";
  await assert.rejects(release(files, r), /latest/);
  assert.equal(r.published.length, 0);
});
