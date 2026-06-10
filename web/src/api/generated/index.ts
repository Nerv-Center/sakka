// Barrel for the GENERATED API contracts. Everything in this directory
// (including this file) is produced by `just gen-api-schema`
// (schemars -> JSON Schema -> schema2typebox) and committed; CI fails if
// it is stale. Do not edit - change the Rust struct and regenerate.
//
// Each name is both a runtime TypeBox schema (for Value.Check) and a TS
// type (via Static<>) - import whichever facet you need.
export { InvitationListResponse } from './invitation_list_response.tb'
export { PostFull } from './post_full.tb'
export { PostLight } from './post_light.tb'
export { SpaceInfo } from './space_info.tb'
export { UserEntry } from './user_entry.tb'
export { UserInfo } from './user_info.tb'
export { UserListResponse } from './user_list_response.tb'
export { UserProfileResponse } from './user_profile_response.tb'
