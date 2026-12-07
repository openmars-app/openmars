function jsonContainer(value: unknown): value is object {
  return (
    value !== null &&
    typeof value === "object" &&
    (Array.isArray(value) || Object.getPrototypeOf(value) === Object.prototype)
  );
}

function copyContainer(value: object): Record<string, unknown> {
  return (Array.isArray(value) ? value.slice() : { ...value }) as Record<string, unknown>;
}

/** Preserve unchanged JSON subtrees when replacing an authoritative snapshot. */
export function shareUnchanged<T>(previous: T, next: T): T {
  if (Object.is(previous, next)) {
    return previous;
  }
  if (
    !jsonContainer(previous) ||
    !jsonContainer(next) ||
    Array.isArray(previous) !== Array.isArray(next)
  ) {
    return next;
  }
  const before = previous as Record<string, unknown>;
  const after = next as Record<string, unknown>;
  const keys = Object.keys(after);
  const sameShape =
    keys.length === Object.keys(before).length &&
    (!Array.isArray(next) || next.length === (previous as unknown[]).length);
  // Most of an authoritative snapshot is unchanged. Allocate a shared container
  // only after discovering a difference, instead of copying every card and rule.
  let result = sameShape ? null : copyContainer(next);
  for (let index = 0; index < keys.length; index++) {
    const key = keys[index];
    const value = shareUnchanged(before[key], after[key]);
    if (!result && (!Object.hasOwn(before, key) || !Object.is(value, before[key]))) {
      result = copyContainer(next);
      for (let shared = 0; shared < index; shared++) {
        result[keys[shared]] = before[keys[shared]];
      }
    }
    if (result) {
      result[key] = value;
    }
  }
  return result ? (result as T) : previous;
}

/**
 * Deep comparison utility to find changed paths between two objects
 */
export function findChangedPaths(oldObj: any, newObj: any, currentPath: string = ""): Set<string> {
  const changedPaths = new Set<string>();

  if (oldObj === newObj) return changedPaths;
  if (oldObj == null || newObj == null) {
    if (oldObj !== newObj && currentPath) {
      changedPaths.add(currentPath);
    }
    return changedPaths;
  }

  const oldType = typeof oldObj;
  const newType = typeof newObj;

  if (oldType !== newType) {
    if (currentPath) changedPaths.add(currentPath);
    return changedPaths;
  }

  if (oldType !== "object") {
    if (oldObj !== newObj && currentPath) {
      changedPaths.add(currentPath);
    }
    return changedPaths;
  }

  const oldIsArray = Array.isArray(oldObj);
  const newIsArray = Array.isArray(newObj);

  if (oldIsArray !== newIsArray) {
    if (currentPath) changedPaths.add(currentPath);
    return changedPaths;
  }

  if (oldIsArray) {
    if (oldObj.length !== newObj.length && currentPath) {
      changedPaths.add(currentPath);
    }

    const maxLength = Math.max(oldObj.length, newObj.length);
    for (let i = 0; i < maxLength; i++) {
      const elementPath = currentPath ? `${currentPath}.${i}` : String(i);
      if (i >= oldObj.length || i >= newObj.length) {
        changedPaths.add(elementPath);
      } else {
        const elementChanges = findChangedPaths(oldObj[i], newObj[i], elementPath);
        elementChanges.forEach((path) => changedPaths.add(path));
      }
    }
    return changedPaths;
  }

  const allKeys = new Set([...Object.keys(oldObj), ...Object.keys(newObj)]);

  for (const key of allKeys) {
    const keyPath = currentPath ? `${currentPath}.${key}` : key;

    if (!(key in oldObj)) {
      changedPaths.add(keyPath);
    } else if (!(key in newObj)) {
      changedPaths.add(keyPath);
    } else {
      const propertyChanges = findChangedPaths(oldObj[key], newObj[key], keyPath);
      propertyChanges.forEach((path) => changedPaths.add(path));
    }
  }

  return changedPaths;
}

/**
 * Deep clone an object
 */
export function deepClone<T>(obj: T): T {
  if (obj === null || typeof obj !== "object") {
    return obj;
  }

  if (obj instanceof Date) {
    return new Date(obj.getTime()) as any;
  }

  if (Array.isArray(obj)) {
    return obj.map((item) => deepClone(item)) as any;
  }

  const clonedObj: any = {};
  for (const key in obj) {
    if (Object.prototype.hasOwnProperty.call(obj, key)) {
      clonedObj[key] = deepClone(obj[key]);
    }
  }

  return clonedObj;
}
