// The answers' validators, compiled here rather than in the page: the host's strict script-src runs no eval.
import { readFileSync, writeFileSync } from "node:fs";

import { compileValidators } from "@evinvest/api/compile";

writeFileSync("src/shared/api/validators.ts", compileValidators(JSON.parse(readFileSync("src/shared/api/openapi.json", "utf8"))));
