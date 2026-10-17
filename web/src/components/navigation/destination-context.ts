import { inject, type InjectionKey, type ComputedRef } from 'vue'

export const destinationOwner: InjectionKey<ComputedRef<string | undefined>> = Symbol('destination-owner')
export const useDestinationOwner = () => inject(destinationOwner, undefined)
