package tarkka.sandbox;

import java.nio.file.Path;

/** What the JDK's own way of finding a file's real path is replaced with. */
public final class RealPath {
    private RealPath() {}

    /** {@code path} from the root, without {@code .} or {@code ..}, as its folders can't be listed. */
    public static String of(Path path, boolean followLinks) {
        return path.toAbsolutePath().normalize().toString();
    }
}
