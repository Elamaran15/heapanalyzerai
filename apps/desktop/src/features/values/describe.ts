import type { FieldView, ObjectSummary } from "../../ipc/types";

/** `com.example.Order` → `Order`; generated lambda suffixes (`$$Lambda$2048+0x…`) are cut to `$$Lambda`. */
export function shortType(className: string): string {
  const simple = className.slice(className.lastIndexOf(".") + 1);
  const lambda = simple.indexOf("$$Lambda");
  return lambda >= 0 ? simple.slice(0, lambda + "$$Lambda".length) : simple;
}

const BOXED = /^java\.lang\.(Integer|Long|Short|Byte|Double|Float|Boolean|Character)$/;
const COLLECTION = /^java\.util\.(concurrent\.)?(ArrayList|LinkedList|HashMap|LinkedHashMap|HashSet|LinkedHashSet|TreeMap|TreeSet|ConcurrentHashMap|ArrayDeque|Vector|Hashtable)$/;

/** Which classes need their first fields read to be summarised. */
export const needsScalars = (className: string) => BOXED.test(className) || COLLECTION.test(className) || !className.startsWith("java.");

const field = (fields: FieldView[] | undefined, name: string) => fields?.find((f) => f.name === name);
const grouped = (s: string) => (/^\d+$/.test(s) ? Number(s).toLocaleString("en-US") : s);

/** One readable value for an object: its text, number, enum name, size, or type. Heap text keeps its masked flag. */
export function describeValue(s: ObjectSummary, scalars?: FieldView[]): { text: string; masked: boolean } {
  if (s.preview) return { text: `"${s.preview.text}"`, masked: s.preview.masked };
  const type = shortType(s.class_name);
  if ((s.kind === "primitive_array" || s.kind === "object_array") && s.length != null) {
    return { text: `${type.replace(/\[\]$/, "")}[${s.length.toLocaleString("en-US")}]`, masked: false };
  }
  if (BOXED.test(s.class_name)) {
    const v = field(scalars, "value");
    if (v?.value.kind === "primitive") return { text: v.value.display, masked: v.value.masked };
  }
  // An enum constant has a `name` string and an `ordinal`.
  const name = field(scalars, "name");
  if (name?.value.preview && field(scalars, "ordinal")) return { text: name.value.preview.text, masked: name.value.preview.masked };
  if (COLLECTION.test(s.class_name)) {
    const size = field(scalars, "size") ?? field(scalars, "baseCount") ?? field(scalars, "elementCount") ?? field(scalars, "count");
    if (size?.value.kind === "primitive") return { text: `${type}[${grouped(size.value.display)}]`, masked: false };
  }
  return { text: type, masked: false };
}
