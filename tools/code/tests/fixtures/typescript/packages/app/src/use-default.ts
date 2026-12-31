import makeWidget from '@alias/default-export'; // @r:T02
import buildWidget from '@fix/core/default-export'; // @a:T02=buildWidget
import { makeWidget as fromBarrel } from '@fix/core'; // @r:T02 @a:T02=fromBarrel

export const widgets = [makeWidget(1), buildWidget(2), fromBarrel(3)]; // @r:T02 @a:T02=buildWidget @a:T02=fromBarrel
