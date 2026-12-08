export type * from "s1-native";

export type ConnectSignInKind = NonNullable<import("s1-native").ConnectSignInView["kind"]>;
export type EnvironmentRenameBlocked = NonNullable<import("s1-native").EnvironmentView["renameBlocked"]>;
export type WelcomeImportSelection = { knownKeys: string[]; keys: string[]; optedOut: boolean };

export type ThreadRef = { envId: string; threadId: string };
