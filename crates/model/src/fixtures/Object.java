package java.lang;

/**
 * The root of every class. Each one that names no other class to extend extends this one, and
 * arrays have its methods too.
 *
 * @see Class
 */
public class Object {
    /** Makes a new object. */
    public Object() {}

    /** The class it was made as, which may extend the one a variable holding it names. */
    public final native Class<?> getClass();

    /** A number that's the same for two objects that are equal. */
    public native int hashCode();

    /**
     * Whether {@code other} counts as this one, which only the same object does unless a class
     * says otherwise.
     */
    public boolean equals(Object other) {
        return this == other;
    }

    /** What it shows as, which a class usually says better. */
    public String toString() {
        return getClass().getName() + "@" + Integer.toHexString(hashCode());
    }

    /** Wakes one of the threads waiting on it. */
    public final native void notify();

    /** Waits until another thread notifies it. */
    public final void wait() throws InterruptedException {
        wait(0L);
    }

    /** Waits until another thread notifies it, for {@code millis} at most. */
    public final void wait(long millis) throws InterruptedException {
        if (millis < 0) {
            throw new IllegalArgumentException("a wait can't be shorter than nothing");
        }
        waitFor(millis);
    }

    private final native void waitFor(long millis) throws InterruptedException;
}
