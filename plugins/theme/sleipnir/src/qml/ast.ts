export type ScriptValue = Readonly<{ kind: "script"; source: string; block: boolean; callable?: boolean; literal?: { value: unknown }; line: number }>;
export type ObjectValue = Readonly<{ kind: "object"; object: QmlObject }>;
export type ListValue = Readonly<{ kind: "list"; items: readonly QmlObject[] }>;
export type Value = ScriptValue | ObjectValue | ListValue;

export type Member =
  | Readonly<{ kind: "property"; name: string; type: string; readonly: boolean; default?: boolean; value?: Value }>
  | Readonly<{ kind: "signal"; name: string; params: readonly string[] }>
  | Readonly<{ kind: "function"; name: string; params: string; body: string; line: number }>
  | Readonly<{ kind: "binding"; path: readonly string[]; value: Value }>
  | Readonly<{ kind: "child"; object: QmlObject }>;

export type QmlObject = Readonly<{ type: string; on?: string; members: readonly Member[]; line: number }>;
export type Import = Readonly<{ uri: string; file: boolean; qualifier?: string }>;
export type QmlDocument = Readonly<{ path: string; imports: readonly Import[]; root: QmlObject }>;
