package tarkka.sandbox;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.nio.file.attribute.BasicFileAttributes;

/** What the JDK's own way of finding a file's real path is replaced with. */
public final class RealPath {
    private RealPath() {}

    /**
     * {@code path} from the root, without {@code .} or {@code ..}, as its folders can't be listed.
     * Links in it stay.
     */
    public static String of(Path path, boolean followLinks) throws NoSuchFileException {
        try {
            Files.readAttributes(path, BasicFileAttributes.class);
        } catch (NoSuchFileException missing) {
            throw missing;
        } catch (IOException unreadable) {
            // It's there, such as a folder above those the sandbox is given.
        }
        return path.toAbsolutePath().normalize().toString();
    }
}
