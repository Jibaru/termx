import schemaJson from "../../../../docs/config.schema.json";

/**
 * The JSON Schema of `config.toml` (`docs/config.schema.json`, generated
 * from the Rust types, which a Rust test keeps current), read for the
 * settings screen: its sections, their options, and how to edit each.
 */

export interface SchemaNode {
  title?: string;
  description?: string;
  type?: string | string[];
  minimum?: number;
  maximum?: number;
  default?: unknown;
  oneOf?: SchemaNode[];
  anyOf?: SchemaNode[];
  enum?: string[];
  const?: string;
  properties?: Record<string, SchemaNode>;
  items?: SchemaNode;
  $ref?: string;
  "x-termx-order"?: string[];
  "x-termx-command"?: string;
  "x-termx-defaults"?: Record<string, string | null>;
  "x-termx-scope"?: string;
}

export const CONFIG_SCHEMA = schemaJson as unknown as SchemaNode & {
  $defs: Record<string, SchemaNode>;
};

/** `node`, with its `$ref` followed. */
export function resolve(node: SchemaNode): SchemaNode {
  let current = node;
  for (let depth = 0; depth < 8 && current.$ref; depth += 1) {
    const name = current.$ref.replace("#/$defs/", "");
    const target = CONFIG_SCHEMA.$defs[name];
    if (!target) break;
    current = target;
  }
  return current;
}

/** The keys of an object schema, in the order they are documented. */
export function orderOf(node: SchemaNode): string[] {
  const keys = [...(node["x-termx-order"] ?? [])];
  for (const key of Object.keys(node.properties ?? {})) if (!keys.includes(key)) keys.push(key);
  return keys;
}

export type FieldKind = "boolean" | "choice" | "integer" | "number" | "string" | "list";

export interface Choice {
  value: string;
  description: string;
}

/** An option, as the settings screen edits it. */
export interface Field {
  /** The dotted key: `font.size`. */
  path: string;
  title: string;
  description: string;
  kind: FieldKind;
  choices: Choice[];
  minimum?: number;
  maximum?: number;
  default: unknown;
}

function choicesOf(node: SchemaNode): Choice[] {
  const branches = node.oneOf ?? node.anyOf;
  if (branches) {
    return branches.flatMap((branch) =>
      branch.const === undefined
        ? []
        : [{ value: branch.const, description: branch.description ?? "" }],
    );
  }
  return (node.enum ?? []).map((value) => ({ value, description: "" }));
}

function kindOf(node: SchemaNode, choices: Choice[]): FieldKind {
  if (choices.length > 0) return "choice";
  switch (node.type) {
    case "boolean":
      return "boolean";
    case "integer":
      return "integer";
    case "number":
      return "number";
    case "array":
      return "list";
    default:
      return "string";
  }
}

/** The option at `path` of `property`, a property schema. */
export function fieldOf(path: string, property: SchemaNode, fallbackDefault?: unknown): Field {
  const node = resolve(property);
  const choices = choicesOf(node);
  return {
    path,
    title: property.title ?? node.title ?? path,
    description: property.description ?? "",
    kind: kindOf(node, choices),
    choices,
    ...(node.minimum === undefined ? {} : { minimum: node.minimum }),
    ...(node.maximum === undefined ? {} : { maximum: node.maximum }),
    default: property.default ?? fallbackDefault,
  };
}

export interface Section {
  /** `font`, or `theme` for the top-level theme. */
  key: string;
  title: string;
  description: string;
  fields: Field[];
}

/** The sections of the settings, in the order of the file. */
export function sections(): Section[] {
  const result: Section[] = [];
  const properties = CONFIG_SCHEMA.properties ?? {};
  for (const key of orderOf(CONFIG_SCHEMA)) {
    const property = properties[key];
    if (!property || key === "version") continue;
    const node = resolve(property);
    if (node.properties && key !== "keybindings") {
      const defaults = (property.default ?? {}) as Record<string, unknown>;
      result.push({
        key,
        title: property.title ?? key,
        description: property.description ?? "",
        fields: orderOf(node).flatMap((name) => {
          const child = node.properties?.[name];
          return child ? [fieldOf(`${key}.${name}`, child, defaults[name])] : [];
        }),
      });
    } else {
      result.push({
        key,
        title: property.title ?? key,
        description: property.description ?? "",
        fields: key === "keybindings" ? [] : [fieldOf(key, property)],
      });
    }
  }
  return result;
}

/** A bindable action, from the schema of `[keybindings]`. */
export interface ActionField {
  /** Its key in `[keybindings]`: `new_session`. */
  key: string;
  /** The command of the window: `newSession`. */
  command: string;
  title: string;
  /** Its default chord per platform, as written in the file. */
  defaults: Record<string, string | null>;
  scope: string;
}

/** Every action that can be bound, in order. */
export function actions(): ActionField[] {
  const property = CONFIG_SCHEMA.properties?.keybindings;
  if (!property) return [];
  const node = resolve(property);
  return orderOf(node).flatMap((key) => {
    const action = node.properties?.[key];
    if (!action) return [];
    return [
      {
        key,
        command: action["x-termx-command"] ?? key,
        title: action.title ?? key,
        defaults: action["x-termx-defaults"] ?? {},
        scope: action["x-termx-scope"] ?? "global",
      },
    ];
  });
}

/** The value at the dotted `path` of `config`. */
export function valueAt(config: unknown, path: string): unknown {
  let node: unknown = config;
  for (const part of path.split(".")) {
    if (node === null || typeof node !== "object") return undefined;
    node = (node as Record<string, unknown>)[part];
  }
  return node;
}

/**
 * What a search of the settings finds: for each section it finds, `"all"`
 * when the section itself matches (its title or description), or the keys
 * of the options that match (their title, description or key; for the key
 * bindings, the titles of the actions). Case and accents aside, as a plain
 * substring, as the search of System Settings does. Without a query,
 * every section.
 */
export function searchSettings(
  all: readonly Section[],
  bindable: readonly ActionField[],
  query: string,
): Map<string, "all" | Set<string>> {
  const found = new Map<string, "all" | Set<string>>();
  const needle = fold(query.trim());
  for (const section of all) {
    if (needle === "" || has(needle, section.title, section.description)) {
      found.set(section.key, "all");
      continue;
    }
    const keys = new Set<string>();
    for (const field of section.fields) {
      if (has(needle, field.title, field.description, field.path)) keys.add(field.path);
    }
    if (section.key === "keybindings") {
      for (const action of bindable) {
        if (has(needle, action.title, action.key)) keys.add(`keybindings.${action.key}`);
      }
    }
    if (keys.size > 0) found.set(section.key, keys);
  }
  return found;
}

function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

function has(needle: string, ...texts: string[]): boolean {
  return texts.some((text) => fold(text).includes(needle));
}

/** Whether the choices of `field` fit a segmented control: few and short. */
export function isSegmented(field: Field): boolean {
  return (
    field.kind === "choice" &&
    field.choices.length >= 2 &&
    field.choices.length <= 3 &&
    field.choices.every((choice) => choice.value.length <= 10)
  );
}

/**
 * How much a click of the stepper of `field` changes it: a tenth for a
 * small range of decimals (a line height), else a step that crosses the
 * range in some hundred clicks or fewer (1 for a font size, 100 for a
 * delay in milliseconds up to a minute).
 */
export function stepOf(field: Field): number {
  const range =
    field.minimum !== undefined && field.maximum !== undefined
      ? field.maximum - field.minimum
      : 100;
  if (field.kind === "number" && range < 20) return 0.1;
  return Math.max(1, 10 ** (Math.floor(Math.log10(Math.max(range, 1))) - 2));
}
