export type * from "s1-native";

export type ConnectSignInKind = NonNullable<import("s1-native").ConnectSignInView["kind"]>;
export type EnvironmentRenameBlocked = NonNullable<import("s1-native").EnvironmentView["renameBlocked"]>;
export type WelcomeImportSelection = { knownKeys: string[]; keys: string[]; optedOut: boolean };

export type ReviewScope = "all" | import("s1-native").ForgeListKind;
export type ThreadRef = { envId: string; threadId: string };
