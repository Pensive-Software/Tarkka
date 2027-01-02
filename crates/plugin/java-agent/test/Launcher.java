package org.codehaus.plexus.classworlds.launcher;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Stands in for what starts Maven, and writes what it was started with where its last argument says. */
public class Launcher {
    public static void main(String[] arguments) throws Exception {
        List<String> told = new ArrayList<>(List.of(arguments));
        for (String name : List.of("maven.home", "classworlds.conf", "from.jvm.config")) {
            told.add(name + "=" + System.getProperty(name));
        }
        told.add("user.home=" + System.getProperty("user.home"));
        for (String argument : arguments) {
            if (argument.startsWith("-Doutside=")) {
                told.add("reads outside: " + reads(Path.of(argument.substring("-Doutside=".length()))));
            }
        }
        told.add("in " + Path.of("").toAbsolutePath().getFileName());
        told.add(Files.readString(Path.of(arguments[List.of(arguments).indexOf("--global-settings") + 1])));
        String last = arguments[arguments.length - 1];
        if (last.equals("fail")) {
            System.out.println("[ERROR] It failed as it was told to");
            System.exit(1);
        }
        Files.write(Path.of(last), told);
    }

    private static boolean reads(Path file) {
        try {
            Files.readString(file);
            return true;
        } catch (IOException | SecurityException error) {
            return false;
        }
    }
}
