/**
 * The API a hook script receives inside the emulator process. A plugin lists the hook function in
 * `hooks.scripts`; the function is sent as source text, so it cannot capture anything from the
 * plugin module.
 */

export type NativeType = "void" | "bool" | "i32" | "u32" | "pointer";

/**
 * A native address. Addresses are BigInts: an arm64 pointer can carry a tag in its top byte, past what a
 * number holds exactly. Offset one with BigInt arithmetic, such as `address + 8n`. Where an address is
 * taken, a whole number that a number holds exactly works too.
 */
export type Address = bigint;

/** A value passed in a native argument or register: a boolean, a number, or an address. */
export type NativeValue = number | bigint | boolean;

export type PromptButton = { label: string, role: string | null };

export type PromptRequest = {
    kind: "keyboard" | "message",
    title: string,
    text: string,
    initialText?: string,
    maxLength?: number | null,
    error: string | null,
    buttons: PromptButton[],
};

export type PromptReply = { button: number | null, text?: string | null };

/**
 * Receives the hooked call's arguments, `pointer` ones as addresses; return a value, a promise of one, or
 * `Hook.next` to run the original.
 */
export type Interceptor = (args: any[], original: (...args: NativeValue[]) => any) => unknown;

/** `pump`: a native function the hooked thread calls while it waits on a promise, such as Qt's `processEvents`. */
export type InterceptOptions = { pump?: Address };

/** A Java object a `Hook.java` call returned, kept alive until it is released. */
export type JavaObject = { readonly handle: number };

/** A class name, such as `org.example.NativeLibrary`, for a static member; or an object for an instance member. */
export type JavaTarget = string | JavaObject;

export type JavaValue = boolean | number | bigint | string | number[] | JavaObject | null | undefined;

/**
 * Calls into the emulator's Java code, loading classes through the emulator's own class loader. Arguments
 * and results convert by the JNI signature: primitives as numbers and booleans, a `long` result as a BigInt
 * (a `long` argument takes a BigInt or a number), `String` as a string,
 * `int[]` and `float[]` from arrays, and any other object as a `JavaObject`. A Java exception throws.
 */
export type HookJava = {
    call(target: JavaTarget, method: string, signature: string, ...args: JavaValue[]): any,
    field(target: JavaTarget, name: string, signature: string): any,
    /**
     * Calls the JNI function at `address`, such as a `Java_…` export found with `symbol`, as a static native
     * method of `signature`: with the calling thread's `JNIEnv` and no class. At most six arguments, none a
     * float or double. This reaches native methods whose Java declarations a release build stripped.
     */
    native(address: Address, signature: string, ...args: JavaValue[]): any,
    release(object: JavaObject): void,
};

/**
 * The session's mapped controls and Polymer's hotkey keys. Without an input definition, virtual pads use
 * Android `KeyEvent` keycodes and `MotionEvent` axes. Sticks run from -1 to 1 with down positive, triggers from 0 to 1. A pointer runs
 * from -1 to 1 on each axis with up positive. A touch is a finger or the primary mouse button on the screen
 * `surface`, from 0 at its left and top to 1 at its right and bottom.
 */
export type HookInputEvent =
    | { kind: "control", player: number, group: string, id: number, component?: string, value: number, down: boolean }
    | { kind: "button", player: number, keyCode: number, down: boolean }
    | { kind: "axis", player: number, axis: number, value: number }
    | { kind: "pointer", player: number, x: number, y: number }
    | { kind: "touch", surface: number, x: number, y: number, down: boolean }
    | { kind: "key", code: string, keyCode: number, down: boolean };

export type HookApi = {
    /** The module named `name`, or the main executable without one; `0n` when it is not loaded. */
    module(name?: string): Address,
    /** The exported symbol `name` of `module`, or `0n`. */
    symbol(module: Address, name: string): Address,
    vtables(module: Address, typeName: string): { offset: number, address: Address }[],
    read(address: Address, type: "pointer"): Address,
    read(address: Address, type: "bool"): boolean,
    read(address: Address, type: "i32" | "u32"): number,
    write(address: Address, type: NativeType, value: NativeValue): void,
    readUtf8(address: Address, length?: number): string,
    readUtf16(address: Address, length?: number): string,
    alloc(size: number): Address,
    free(address: Address): void,
    utf8(text: string): Address,
    utf16(text: string): Address,
    call(address: Address, returns: "void", ...args: NativeValue[]): undefined,
    call(address: Address, returns: "bool", ...args: NativeValue[]): boolean,
    call(address: Address, returns: "i32" | "u32", ...args: NativeValue[]): number,
    call(address: Address, returns: "pointer", ...args: NativeValue[]): Address,
    /**
     * Calls a function that returns an object by value into `result`: through x8 on arm64, as the first
     * argument elsewhere. MSVC member functions take it after `this`; pass it explicitly with `call`.
     */
    callStruct(address: Address, result: Address, ...args: NativeValue[]): void,
    /** Atomically adds `delta` to the 32-bit integer at `address` and returns its previous value. */
    atomicAdd(address: Address, delta: number): number,
    intercept(address: Address, params: NativeType[], returns: NativeType, callback: Interceptor, options?: InterceptOptions): boolean,
    /** Returns a native function pointer that runs `callback`, for APIs that take one such as `SetTimer`; `0n` when it cannot. */
    callback(params: NativeType[], returns: NativeType, callback: Interceptor): Address,
    patch(slot: Address, params: NativeType[], returns: NativeType, callback: Interceptor, options?: InterceptOptions): boolean,
    thread(task: () => unknown): void,
    /** Runs `task` on the main thread through the main dispatch queue. macOS only. */
    main?(task: () => void): void,
    prompt(request: PromptRequest): Promise<PromptReply>,
    log(message: string): void,
    /** Android only. */
    java?: HookJava,
    rumble?(className: string, method: string, durationMs: number): boolean,
    pollRumble?(count: number, read: (players: number[]) => number[]): boolean,
    /** Delivers each input event to `handler`, on the input thread. Android only. */
    input?(handler: (event: HookInputEvent) => void, definition?: HookInputDefinition): void,
    /**
     * Replaces the motion the guest reads from the device's accelerometer and gyroscope with `player`'s,
     * as its port maps it. The readings follow the display's rotation, for a guest that turns them back itself;
     * pass `upright` for one that reads them as if the display never rotates. The screen stops rotating once the
     * guest reads any motion sensor. Returns whether the sensors were taken over. Android only.
     */
    sensors?(player: number, upright?: boolean): boolean,
    readonly next: symbol,
    readonly platform: { os: "windows" | "macos" | "linux" | "android", arch: "x86_64" | "aarch64" },
};

/** The script's end of a plugin `Channel`, passed when the plugin lists `{ script, channel }`. */
export type HookChannel = {
    /** Answers the plugin's `channel.request` calls; one request is handled at a time. */
    handle(handler: (request: Uint8Array) => Uint8Array | void | Promise<Uint8Array | void>): void,
};

export type HookScript<Kwargs extends Record<string, unknown> = Record<string, unknown>> =
    (hook: HookApi, channel: HookChannel | undefined, kwargs: Kwargs) => void;

export type HookInputTarget = number | {
    id: number,
    component?: string,
    signed?: boolean,
    scale?: 1 | -1,
    threshold?: number,
};

export type HookInputDefinition = {
    mapping?: Record<string, Record<string, HookInputTarget>>,
    layouts?: Record<string, Record<string, Record<string, HookInputTarget>>>,
};

export type HookRegistration<Kwargs extends Record<string, unknown> = Record<string, unknown>> = {
    script: HookScript<Kwargs>,
    channel?: import("./channel.d.ts").Channel,
} & Kwargs;
